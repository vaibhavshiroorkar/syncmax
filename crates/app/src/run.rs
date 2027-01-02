//! The daemon inside the app: start, stop, and sync once for a phone's
//! background job.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use syncmax_daemon::daemon::{self, RunOptions};
use syncmax_daemon::status::QUIET;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::view::FolderView;
use crate::{App, Error, Result};

pub(crate) struct Running {
    stop: oneshot::Sender<()>,
    task: JoinHandle<syncmax_daemon::Result<()>>,
    pub(crate) addrs: Vec<SocketAddr>,
}

/// How a [`App::sync_once`] run ended.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncReport {
    /// Every folder is idle and caught up with every peer.
    pub synced: bool,
    /// Why it ended, in words for a log or a notification.
    pub reason: String,
    pub seconds: f64,
}

/// A run counts as done once this state has held this long: right after a
/// link opens, both sides look idle until the first index batch arrives.
const SETTLED_FOR: Duration = QUIET;
const POLL: Duration = Duration::from_millis(250);

impl App {
    pub fn is_running(&self) -> bool {
        self.daemon.lock().expect("daemon lock").is_some()
    }

    /// Start the daemon and keep it running until [`App::stop`]. Returns
    /// once it listens.
    pub fn start(&self) -> Result<()> {
        self.wanted.store(true, Ordering::SeqCst);
        self.start_daemon()
    }

    /// Stop the daemon, unless a background run still needs it; that run
    /// stops it when it ends. Returns whether it was running.
    pub fn stop(&self) -> Result<bool> {
        self.wanted.store(false, Ordering::SeqCst);
        if self.busy.load(Ordering::SeqCst) > 0 {
            return Ok(self.is_running());
        }
        self.stop_daemon()
    }

    pub(crate) fn start_daemon(&self) -> Result<()> {
        // A background run must not reopen a removed folder between
        // stopping the old daemon and saving the new config.
        let _config = self.config.lock().expect("config lock");
        self.start_with_config_locked()
    }

    pub(crate) fn start_with_config_locked(&self) -> Result<()> {
        let mut slot = self.daemon.lock().expect("daemon lock");
        if slot.is_some() {
            return Ok(());
        }
        if !self.is_set_up() {
            return Err(Error::State("set the device up first".into()));
        }
        let (stop, stop_rx) = oneshot::channel::<()>();
        let (ready, ready_rx) = oneshot::channel();
        let opts = RunOptions {
            opener: self.opener.clone(),
            pair_inbox: self.pair_inbox.clone(),
            calls: Some(self.calls.clone()),
            gates: Some(self.gates.clone()),
            conditions: self.conditions.clone(),
            ready: Some(ready),
        };
        let home = self.home.clone();
        let mut task = self.rt.spawn(async move {
            let stopped = async {
                let _ = stop_rx.await;
            };
            let ended = daemon::run(&home, opts, stopped).await;
            if let Err(e) = &ended {
                syncmax_types::log!("syncing ended with an error", "{e}");
            }
            ended
        });
        let addrs = self.rt.block_on(async {
            match ready_rx.await {
                Ok(addrs) => Ok(addrs),
                // The daemon dropped the sender: it ended. Report why.
                Err(_) => Err(match (&mut task).await {
                    Ok(Ok(())) => Error::State("daemon stopped while starting".into()),
                    Ok(Err(e)) => e.into(),
                    Err(e) => Error::State(format!("daemon task: {e}")),
                }),
            }
        })?;
        *slot = Some(Running { stop, task, addrs });
        Ok(())
    }

    /// Stop the daemon and wait for its folders to close. Returns whether
    /// it was running.
    pub(crate) fn stop_daemon(&self) -> Result<bool> {
        let Some(r) = self.daemon.lock().expect("daemon lock").take() else {
            return Ok(false);
        };
        let _ = r.stop.send(());
        match self.rt.block_on(r.task) {
            Ok(Ok(())) => Ok(true),
            Ok(Err(e)) => Err(e.into()),
            Err(e) => Err(Error::State(format!("daemon task: {e}"))),
        }
    }

    /// Where the running daemon listens.
    pub fn listen_addrs(&self) -> Vec<SocketAddr> {
        self.daemon
            .lock()
            .expect("daemon lock")
            .as_ref()
            .map(|r| r.addrs.clone())
            .unwrap_or_default()
    }

    /// Sync until every live folder is idle and caught up with every peer,
    /// or `budget` runs out, or no peer answers within `connect_wait`.
    /// Paused folders stay paused (D25), and folders whose network or
    /// power rule is unmet keep waiting (D29). Starts the daemon for the run and
    /// stops it after, unless the UI wants it running ([`App::start`]).
    /// This is a phone's background job.
    pub fn sync_once(&self, budget: Duration, connect_wait: Duration) -> Result<SyncReport> {
        self.bounded(|| {
            self.start_daemon()?;
            self.sync_until_settled(Run::Live, budget, connect_wait)
        })
    }

    /// Run `f` with the daemon kept up for it, then stop the daemon unless
    /// the UI wants it or another bounded run still needs it.
    pub(crate) fn bounded<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let r = f();
        let others = self.busy.fetch_sub(1, Ordering::SeqCst) - 1;
        // Leave the daemon to the UI if it asked for it meanwhile.
        if others == 0 && !self.wanted.load(Ordering::SeqCst) {
            self.stop_daemon()?;
        }
        r
    }

    /// Wait until the folders of `run` settle; the daemon runs already.
    pub(crate) fn sync_until_settled(
        &self,
        run: Run<'_>,
        budget: Duration,
        connect_wait: Duration,
    ) -> Result<SyncReport> {
        let started = Instant::now();
        let since = syncmax_daemon::folder::now();
        // An idle folder writes no status by itself, and [`settled`] needs
        // one from after `since`.
        for g in self.gates.lock().expect("folder gates lock").values() {
            g.want_status();
        }
        let mut calm_from: Option<Instant> = None;
        // A peer that answered and then left is not "no answer".
        let mut seen_link = false;
        let reason = loop {
            std::thread::sleep(POLL);
            let all = self.folders()?;
            let folders = run.pick(&all);
            let waited = started.elapsed() >= connect_wait;
            match settled(&folders, since, waited) {
                Settled::Nothing => break Ok(run.nothing(&all)),
                Settled::Yes => {
                    let t = *calm_from.get_or_insert_with(Instant::now);
                    if t.elapsed() >= SETTLED_FOR {
                        break Ok("synced");
                    }
                }
                Settled::No => calm_from = None,
            }
            if started.elapsed() >= budget {
                break Err("time budget ran out");
            }
            let any_link = folders.iter().any(|f| f.peers.iter().any(|p| p.connected));
            seen_link |= any_link;
            if !any_link && started.elapsed() >= connect_wait {
                break Err(if seen_link {
                    "the paired devices went away before the sync was confirmed"
                } else {
                    "no paired device answered"
                });
            }
        };
        Ok(SyncReport {
            synced: reason.is_ok(),
            reason: reason.unwrap_or_else(|e| e).to_string(),
            seconds: started.elapsed().as_secs_f64(),
        })
    }
}

/// Which folders a bounded run waits for.
#[derive(Clone, Copy)]
pub(crate) enum Run<'a> {
    /// Every folder that is neither paused nor waiting for a network or
    /// power rule (the background job).
    Live,
    /// One folder by id, paused, waiting or not ("sync now", D25).
    Folder(&'a str),
}

impl Run<'_> {
    fn pick(self, all: &[FolderView]) -> Vec<FolderView> {
        all.iter()
            .filter(|f| match self {
                Run::Live => !f.paused && f.waiting.is_empty(),
                Run::Folder(id) => f.id == id,
            })
            .cloned()
            .collect()
    }

    /// Why a run has nothing to wait for.
    fn nothing(self, all: &[FolderView]) -> &'static str {
        match self {
            Run::Folder(_) => "nothing to sync: the folder is not shared",
            Run::Live
                if all
                    .iter()
                    .any(|f| !f.waiting.is_empty() && !f.paused && !f.peers.is_empty()) =>
            {
                "nothing to sync: every shared folder is paused or waiting for Wi-Fi, an unmetered network or charging"
            }
            Run::Live if all.iter().any(|f| f.paused && !f.peers.is_empty()) => {
                "nothing to sync: every shared folder is paused"
            }
            Run::Live => "nothing to sync: no folder is shared",
        }
    }
}

enum Settled {
    Nothing,
    No,
    Yes,
}

/// Whether every shared folder reported, since `since`, that it is idle,
/// linked to every peer and caught up with each, and no peer has sent a
/// frame for [`QUIET`]. Once a run has `waited`, one linked peer is
/// enough: in a folder of several people someone is often away (D61).
fn settled(folders: &[FolderView], since: i64, waited: bool) -> Settled {
    let shared: Vec<&FolderView> = folders.iter().filter(|f| !f.peers.is_empty()).collect();
    if shared.is_empty() {
        return Settled::Nothing;
    }
    let done = shared.iter().all(|f| {
        f.updated_at >= since
            && f.idle
            && f.stopped.is_none()
            && f.peers.iter().any(|p| p.connected)
            && f.peers.iter().all(|p| match p.connected {
                true => p.caught_up,
                false => waited,
            })
            && f.quiet
    });
    if done { Settled::Yes } else { Settled::No }
}
