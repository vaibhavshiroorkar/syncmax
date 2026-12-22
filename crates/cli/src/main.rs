//! The `syncmax` command: a thin shell over `syncmax-daemon` that parses
//! arguments, holds the home lock and prints.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use syncmax_daemon::config::{CloudConf, Home};
use syncmax_daemon::daemon::{self, RunOptions};
use syncmax_daemon::opener::{Opener, StdOpener};
use syncmax_daemon::rules::{self, Conditions};
use syncmax_daemon::{Error, Result, pairing, status};
use tokio::io::AsyncReadExt;

const USAGE: &str = "usage: syncmax [--home DIR] <command>

  init --name NAME [--listen ADDR]     make this device's key and config
  folder add PATH [--name NAME]        start syncing a folder
  folder rename NAME [--folder NAME]   change the label on this device
  folder remove --confirm [--folder NAME]
                                       stop syncing here and keep the files
  folder devices [--folder NAME]       list peers and last contact (Unix ms)
  folder pause [--folder NAME]         stop syncing a folder until resumed
  folder resume [--folder NAME]        sync a paused folder live again
  folder rules [RULE on|off]... [--folder NAME]
                                       list or set when this device syncs it;
                                       RULE: no-mobile-data, no-metered, only-charging
  folder direction [MODE] [--folder NAME]
                                       two-way, send-only, receive-only or backup
  folder ignore [add|remove PATTERN | defaults on|off] [--folder NAME]
                                       list or change what this device skips
  folder push-mine --confirm [--folder NAME]
                                       replace skipped changes on other devices
  folder undo-local --confirm [--folder NAME]
                                       undo unsent changes here
  pair listen --path DIR               show a code; receive a folder into DIR
  pair listen [--folder NAME]          show a code; share a folder
  pair dial CODE [--folder NAME]       pair with a code that asks for a folder
  pair dial CODE --path DIR            pair with a code that shares a folder
  cloud add NAME SCHEME [--folder NAME] [--opt KEY=VALUE]... [--gc]
                                       sync a folder through a cloud store too;
                                       SCHEME: fs, webdav, s3, gdrive, onedrive;
                                       a VALUE of $VAR is read from the environment
  run [--stop-on-stdin-close]          run the daemon until Ctrl-C
  status                               what the running daemon reports
  scan [--folder NAME]                 scan once (daemon stopped)
  history list [PATH] [--folder NAME]  replaced and deleted versions
  history restore ID [--folder NAME]   put a version back
  history keep [DAYS|forever] [--max-mb N|none] [--folder NAME]
                                       show or set how much history stays here
  history empty --confirm [--folder NAME]
                                       remove every kept version here
  --version                            print the version

The home defaults to $SYNCMAX_HOME, else %APPDATA%\\syncmax.
ADDR defaults to 127.0.0.1:0 (a free loopback port); set a fixed port to pair.";

const RULES_HELP: &str =
    "Use no-mobile-data, no-metered or only-charging, each followed by on or off.";

/// Pull `--name VALUE` out of the arguments.
fn take_opt(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    if i + 1 >= args.len() {
        return Err(Error::Config(format!("{name} needs a value")));
    }
    let v = args.remove(i + 1);
    args.remove(i);
    Ok(Some(v))
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let found = args.iter().position(|a| a == name);
    if let Some(i) = found {
        args.remove(i);
    }
    found.is_some()
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}

fn opener() -> Arc<dyn Opener> {
    Arc::new(StdOpener)
}

/// Stop on Ctrl-C, or, if asked, when stdin closes: a parent process (the
/// bench) can stop the daemon cleanly on Windows by closing its stdin, so
/// peers see the connection close at once instead of after an idle timeout.
async fn wait_for_stop(on_stdin_close: bool) {
    let stdin_closed = async {
        if !on_stdin_close {
            return std::future::pending().await;
        }
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 64];
        loop {
            match stdin.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = stdin_closed => {}
    }
}

/// `--path` receives a folder there; otherwise share `--folder` (or the
/// only folder).
fn offer(path: Option<String>, folder: Option<&str>) -> Result<pairing::Offer> {
    Ok(match path {
        Some(p) => pairing::Offer::Take(std::path::absolute(p)?),
        None => pairing::Offer::Give(folder.map(str::to_string)),
    })
}

/// Dial from a node at the configured address, so the other device can
/// dial this one back there.
async fn dial(
    home: &Home,
    code: &syncmax_daemon::PairCode,
    offer: &pairing::Offer,
) -> Result<pairing::Outcome> {
    let cfg = home.load()?;
    let node = syncmax_daemon::Node::bind(&home.key()?, cfg.listen).await?;
    let my_addr = node
        .local_addrs()
        .first()
        .copied()
        .filter(|a| !a.ip().is_unspecified());
    let r = pairing::dial(home, &node, my_addr, code, offer, opener()).await;
    node.close().await;
    r
}

fn print_status(home: &Home) -> Result<()> {
    let cfg = home.load()?;
    let mut all = status::read_all(&home.status_dir())?;
    all.retain_mut(|s| {
        let Some(f) = cfg.folders.iter().find(|f| f.id == s.folder) else {
            return false;
        };
        s.name.clone_from(&f.name);
        true
    });
    if all.is_empty() {
        println!("no status yet: is the daemon running?");
    }
    for s in all {
        println!("{}", serde_json::to_string_pretty(&s).expect("serializes"));
    }
    for mut c in status::read_clouds(&home.status_dir())? {
        let Some(f) = cfg.folders.iter().find(|f| f.id == c.folder) else {
            continue;
        };
        c.name.clone_from(&f.name);
        println!("{}", serde_json::to_string_pretty(&c).expect("serializes"));
    }
    Ok(())
}

fn dispatch(mut args: Vec<String>) -> Result<()> {
    let home = Home(
        take_opt(&mut args, "--home")?
            .map(PathBuf::from)
            .unwrap_or_else(syncmax_daemon::default_home),
    );
    // Read-only commands can run alongside the daemon.

    let folder = take_opt(&mut args, "--folder")?;
    let folder = folder.as_deref();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let _lock = match words.as_slice() {
        ["status"] | ["folder", "devices"] => None,
        _ => Some(home.lock()?),
    };
    match words.as_slice() {
        ["init", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let name = take_opt(&mut rest, "--name")?
                .ok_or_else(|| Error::Config("init needs --name".into()))?;
            let listen = take_opt(&mut rest, "--listen")?
                .unwrap_or_else(|| "127.0.0.1:0".into())
                .parse()
                .map_err(|e| Error::Config(format!("--listen: {e}")))?;
            let id = syncmax_daemon::init(&home, &name, listen)?;
            println!("device {id} ({name})");
            Ok(())
        }
        ["folder", "add", path, rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let name = take_opt(&mut rest, "--name")?;
            let path = std::path::absolute(path)?;
            let f = syncmax_daemon::folder_add(&home, &path, name.as_deref(), opener())?;
            println!("folder {} ({}) at {}", f.name, f.id, f.path.display());
            Ok(())
        }
        ["folder", "rename", _] | ["folder", "remove", "--confirm"] | ["folder", "devices"] => {
            let cfg = home.load()?;
            let f = &cfg.folders[syncmax_daemon::folder_index(&cfg, folder)?];
            match words[1] {
                "rename" => syncmax_daemon::folder_rename(&home, &f.id, words[2])?,
                "remove" => {
                    syncmax_daemon::folder_remove(&home, &f.id)?;
                    println!("Removed {} from this device. Files kept.", f.name);
                }
                _ => {
                    let s = status::read_all(&home.status_dir())?
                        .into_iter()
                        .find(|s| s.folder == f.id);
                    let peers: Vec<_> = cfg
                        .peers
                        .iter()
                        .filter(|p| p.folders.contains(&f.id))
                        .map(|p| {
                            let line = s
                                .as_ref()
                                .and_then(|s| s.peers.iter().find(|x| x.device == p.id));
                            let seen = s.as_ref().and_then(|s| s.last_seen.get(&p.id));
                            serde_json::json!({
                                "name": p.name, "id": p.id,
                                "connected": line.is_some_and(|x| x.connected),
                                "caught_up": line.is_some_and(|x| x.caught_up),
                                "last_seen_ms": seen.map(|ns| ns / 1_000_000)
                            })
                        })
                        .collect();
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&peers).expect("serializes")
                    );
                }
            }
            Ok(())
        }
        ["folder", which @ ("pause" | "resume")] => {
            let f = syncmax_daemon::folder_set_paused(&home, folder, *which == "pause")?;
            let state = if f.paused { "paused" } else { "live" };
            println!("folder {} is {state}", f.name);
            Ok(())
        }
        ["folder", "rules", rest @ ..] => {
            let cfg = home.load()?;
            let mut r = cfg.folders[syncmax_daemon::folder_index(&cfg, folder)?].rules();
            if rest.len() % 2 != 0 {
                return Err(Error::Config(RULES_HELP.into()));
            }
            for pair in rest.chunks(2) {
                let on = match pair[1] {
                    "on" => true,
                    "off" => false,
                    _ => return Err(Error::Config(RULES_HELP.into())),
                };
                match pair[0] {
                    "no-mobile-data" => r.no_mobile_data = on,
                    "no-metered" => r.no_metered = on,
                    "only-charging" => r.only_charging = on,
                    _ => return Err(Error::Config(RULES_HELP.into())),
                }
            }
            if !rest.is_empty() {
                syncmax_daemon::folder_set_rules(&home, folder, r)?;
            }
            let word = |b: bool| if b { "on" } else { "off" };
            println!("no-mobile-data {}", word(r.no_mobile_data));
            println!("no-metered {}", word(r.no_metered));
            println!("only-charging {}", word(r.only_charging));
            Ok(())
        }
        ["folder", "direction", rest @ ..] => {
            use syncmax_daemon::engine::Direction::*;
            let mut e = syncmax_daemon::engine_for(&home, folder, opener())?;
            let mode = match rest {
                [] => e.direction(),
                ["two-way"] => TwoWay,
                ["send-only"] => SendOnly,
                ["receive-only"] => ReceiveOnly {
                    keep_deleted: false,
                },
                ["backup"] => ReceiveOnly { keep_deleted: true },
                _ => {
                    return Err(Error::Config(
                        "Use two-way, send-only, receive-only or backup.".into(),
                    ));
                }
            };
            e.set_direction(mode, syncmax_daemon::folder::now())?;
            let s = e.status()?;
            println!(
                "{mode:?}, {} skipped, {} changed here and not sent",
                s.not_applied, s.not_sent
            );
            Ok(())
        }
        ["folder", "ignore", rest @ ..] => {
            let mut e = syncmax_daemon::engine_for(&home, folder, opener())?;
            let mut s = e.ignores().settings().clone();
            match rest {
                [] => {}
                ["add", p] => {
                    if !s.patterns.iter().any(|x| x == p) {
                        s.patterns.push(p.to_string());
                    }
                }
                ["remove", p] => s.patterns.retain(|x| x != p),
                ["defaults", on @ ("on" | "off")] => s.defaults = *on == "on",
                _ => {
                    return Err(Error::Config(
                        "Use add PATTERN, remove PATTERN or defaults on|off.".into(),
                    ));
                }
            }
            if !rest.is_empty() {
                let now = syncmax_daemon::folder::now();
                e.set_ignores(s.clone(), now)?;
                e.scan(now)?;
            }
            let defaults = if s.defaults { "on" } else { "off" };
            println!("system files skipped: {defaults}");
            for p in &s.patterns {
                println!("  {p}");
            }
            if !rest.is_empty() {
                println!("{} item(s) left out here", e.status()?.ignored);
            }
            Ok(())
        }
        ["folder", action @ ("push-mine" | "undo-local"), "--confirm"] => {
            let mut e = syncmax_daemon::engine_for(&home, folder, opener())?;
            let now = syncmax_daemon::folder::now();
            if *action == "push-mine" {
                e.push_mine(now)?;
            } else {
                e.undo_local(now)?;
            }
            println!("Run sync to finish applying the changes.");
            Ok(())
        }
        ["pair", "listen", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let offer = offer(take_opt(&mut rest, "--path")?, folder)?;
            let o = runtime()?.block_on(pairing::listen(&home, offer, opener(), |code| {
                println!("{code}");
            }))?;
            println!("paired with {}; folder {}", o.peer_name, o.folder_name);
            Ok(())
        }
        ["pair", "dial", code, rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let offer = offer(take_opt(&mut rest, "--path")?, folder)?;
            let code = code.parse().map_err(Error::Net)?;
            let o = runtime()?.block_on(dial(&home, &code, &offer))?;
            println!("paired with {}; folder {}", o.peer_name, o.folder_name);
            Ok(())
        }
        ["run", rest @ ..] => {
            let stdin_stop = rest.contains(&"--stop-on-stdin-close");
            let conditions = Arc::new(Conditions::default());
            let reader_stop = Arc::new(AtomicBool::new(false));
            if let Err(e) = rules::follow_system(conditions.clone(), reader_stop.clone()) {
                eprintln!("syncmax: {e}");
            }
            let opts = RunOptions {
                calls: None,
                gates: None,
                conditions,
                opener: opener(),
                pair_inbox: Arc::new(Mutex::new(None)),
                ready: None,
            };
            let r = runtime()?.block_on(daemon::run(&home, opts, wait_for_stop(stdin_stop)));
            reader_stop.store(true, Ordering::Relaxed);
            r
        }
        ["cloud", "add", name, scheme, rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let gc = take_flag(&mut rest, "--gc");
            let mut options = std::collections::BTreeMap::new();
            while let Some(kv) = take_opt(&mut rest, "--opt")? {
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| Error::Config(format!("--opt {kv}: want KEY=VALUE")))?;
                options.insert(k.to_string(), v.to_string());
            }
            if !rest.is_empty() {
                return Err(Error::Config(format!("cloud add: unexpected {rest:?}")));
            }
            let c = CloudConf {
                name: name.to_string(),
                scheme: scheme.to_string(),
                options,
                folders: Vec::new(),
                gc,
            };
            let c = syncmax_daemon::cloud_add(&home, c, folder)?;
            println!(
                "cloud {} ({}) syncs {} folder(s)",
                c.name,
                c.scheme,
                c.folders.len()
            );
            Ok(())
        }
        ["status"] => print_status(&home),
        ["scan"] => {
            let (r, stopped) = syncmax_daemon::scan(&home, folder, opener())?;
            if let Some(why) = stopped {
                println!("stopped: {why}");
            }
            println!("{} change(s) recorded", r.changed.len() + r.kept_here.len());
            if !r.kept_here.is_empty() {
                println!("{} kept on this device", r.kept_here.len());
            }
            Ok(())
        }
        ["history", "list", rest @ ..] => {
            for h in syncmax_daemon::history_list(&home, folder, rest.first().copied(), opener())? {
                println!(
                    "{:>6}  {}  {}  ({}, {} bytes)",
                    h.id, h.entry.path, h.stored, h.reason, h.entry.size
                );
            }
            Ok(())
        }
        ["history", "keep", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let max_mb = take_opt(&mut rest, "--max-mb")?;
            let (now, _) = syncmax_daemon::history_settings(&home, folder, None, opener())?;
            let mut s = now;
            match rest.as_slice() {
                [] => {}
                [d] if d == "forever" => s.keep_days = None,
                [d] => {
                    s.keep_days = Some(
                        d.parse()
                            .map_err(|_| Error::Config(format!("not a number of days: {d}")))?,
                    )
                }
                _ => return Err(Error::Config(USAGE.into())),
            }
            match max_mb.as_deref() {
                None => {}
                Some("none") => s.max_bytes = None,
                Some(mb) => {
                    let mb: u64 = mb
                        .parse()
                        .map_err(|_| Error::Config(format!("not a size in MB: {mb}")))?;
                    s.max_bytes = Some(mb.saturating_mul(1 << 20));
                }
            }
            let gone = if s == now {
                0
            } else {
                syncmax_daemon::history_settings(&home, folder, Some(s), opener())?.1
            };
            let days = s
                .keep_days
                .map_or("forever".into(), |d| format!("{d} days"));
            let limit = s.max_bytes.map_or("no size limit".into(), |b| {
                format!("at most {} MB", b >> 20)
            });
            println!("keeps history {days}, {limit}");
            if gone > 0 {
                println!("{gone} kept version(s) removed");
            }
            Ok(())
        }
        ["history", "empty", "--confirm"] => {
            let n = syncmax_daemon::history_empty(&home, folder, opener())?;
            println!("{n} kept version(s) removed; the files in the folder stay");
            Ok(())
        }
        ["history", "restore", id] => {
            let id = id
                .parse()
                .map_err(|_| Error::Config(format!("not a history id: {id}")))?;
            let at = syncmax_daemon::history_restore(&home, folder, id, opener())?;
            println!("restored to {at}");
            Ok(())
        }
        _ => Err(Error::Config(USAGE.into())),
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if take_flag(&mut args, "--version") {
        println!("syncmax {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if take_flag(&mut args, "--help") || args.is_empty() {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match dispatch(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("syncmax: {e}");
            ExitCode::FAILURE
        }
    }
}
