use std::path::PathBuf;
use std::process::ExitCode;

use syncmax_cli::config::Home;
use syncmax_cli::{Error, Result, daemon, pairing};

const USAGE: &str = "usage: syncmax [--home DIR] <command>

  init --name NAME [--listen ADDR]     make this device's key and config
  folder add PATH [--name NAME]        start syncing a folder
  pair listen --path DIR               (new device) show a code and wait
  pair dial CODE [--folder NAME]       (existing device) pair and share a folder
  run [--stop-on-stdin-close]          run the daemon until Ctrl-C
  status                               what the running daemon reports
  scan [--folder NAME]                 scan once (daemon stopped)
  history list [PATH] [--folder NAME]  replaced and deleted versions
  history restore ID [--folder NAME]   put a version back
  --version                            print the version

The home defaults to $SYNCMAX_HOME, else %APPDATA%\\syncmax.
ADDR defaults to 127.0.0.1:0 (a free loopback port); set a fixed port to pair.";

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

fn dispatch(mut args: Vec<String>) -> Result<()> {
    let home = Home(
        take_opt(&mut args, "--home")?
            .map(PathBuf::from)
            .unwrap_or_else(syncmax_cli::default_home),
    );
    let folder = take_opt(&mut args, "--folder")?;
    let folder = folder.as_deref();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["init", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let name = take_opt(&mut rest, "--name")?
                .ok_or_else(|| Error::Config("init needs --name".into()))?;
            let listen = take_opt(&mut rest, "--listen")?
                .unwrap_or_else(|| "127.0.0.1:0".into())
                .parse()
                .map_err(|e| Error::Config(format!("--listen: {e}")))?;
            syncmax_cli::init(&home, &name, listen)
        }
        ["folder", "add", path, rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let name = take_opt(&mut rest, "--name")?;
            syncmax_cli::folder_add(&home, &PathBuf::from(path), name.as_deref())
        }
        ["pair", "listen", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let path = take_opt(&mut rest, "--path")?
                .ok_or_else(|| Error::Config("pair listen needs --path".into()))?;
            let path = std::path::absolute(path)?;
            runtime()?.block_on(pairing::listen(&home, path))
        }
        ["pair", "dial", code] => runtime()?.block_on(pairing::dial(&home, code, folder)),
        ["run", rest @ ..] => {
            let stdin_stop = rest.contains(&"--stop-on-stdin-close");
            runtime()?.block_on(daemon::run(home, stdin_stop))
        }
        ["status"] => syncmax_cli::status(&home),
        ["scan"] => syncmax_cli::scan(&home, folder),
        ["history", "list", rest @ ..] => {
            syncmax_cli::history_list(&home, folder, rest.first().copied())
        }
        ["history", "restore", id] => {
            let id = id
                .parse()
                .map_err(|_| Error::Config(format!("not a history id: {id}")))?;
            syncmax_cli::history_restore(&home, folder, id)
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
