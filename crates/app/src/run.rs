//! The daemon inside the app: start, stop, and sync once for a phone's
//! background job.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use syncmax_daemon::daemon::{self, RunOptions};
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
const SETTLED_FOR: Duration = Duration::from_millis(1500);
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
        if self.busy.load(Ordering::SeqCst) {
            return Ok(self.is_running());
        }
        self.stop_daemon()
    }

    pub(crate) fn start_daemon(&self) -> Result<()> {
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
            ready: Some(ready),
        };
        let home = self.home.clone();
        let mut task = self.rt.spawn(async move {
            let stopped = async {
                let _ = stop_rx.await;
            };
            daemon::run(&home, opts, stopped).await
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

    /// Sync until every folder is idle and caught up with every peer, or
    /// `budget` runs out, or no peer answers within `connect_wait`. Starts
    /// the daemon for the run and stops it after, unless the UI wants it
    /// running ([`App::start`]). This is a phone's background job.
    pub fn sync_once(&self, budget: Duration, connect_wait: Duration) -> Result<SyncReport> {
        let started = Instant::now();
        self.busy.store(true, Ordering::SeqCst);
        let r = self.sync_until_settled(started, budget, connect_wait);
        self.busy.store(false, Ordering::SeqCst);
        // Leave the daemon to the UI if it asked for it meanwhile.
        if !self.wanted.load(Ordering::SeqCst) {
            self.stop_daemon()?;
        }
        r
    }

    fn sync_until_settled(
        &self,
        started: Instant,
        budget: Duration,
        connect_wait: Duration,
    ) -> Result<SyncReport> {
        self.start_daemon()?;
        let since = syncmax_daemon::folder::now();
        let mut calm_from: Option<Instant> = None;
        // A peer that answered and then left is not "no answer".
        let mut seen_link = false;
        let reason = loop {
            std::thread::sleep(POLL);
            let folders = self.folders()?;
            match settled(&folders, since) {
                Settled::Nothing => break Ok("nothing to sync: no folder is shared"),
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

enum Settled {
    Nothing,
    No,
    Yes,
}

/// Whether every shared folder reported, since `since`, that it is idle,
/// linked to every peer and caught up with each.
fn settled(folders: &[FolderView], since: i64) -> Settled {
    let shared: Vec<&FolderView> = folders.iter().filter(|f| !f.peers.is_empty()).collect();
    if shared.is_empty() {
        return Settled::Nothing;
    }
    let done = shared.iter().all(|f| {
        f.updated_at >= since
            && f.idle
            && f.stopped.is_none()
            && f.peers.iter().all(|p| p.connected && p.caught_up)
    });
    if done { Settled::Yes } else { Settled::No }
}
