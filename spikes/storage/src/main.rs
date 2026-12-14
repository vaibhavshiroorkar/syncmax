//! Spike M1 (c) runner.
//!
//! Usage: storage-spike <output prefix> <run date> <where> <backend>...
//! Each backend NAME is configured by env vars: SPIKE_NAME_SCHEME (an OpenDAL
//! scheme such as s3, webdav, gdrive, onedrive) and SPIKE_NAME_<OPTION> for
//! each OpenDAL option. A fresh run folder is used under the configured root,
//! and removed at the end.

mod report;
mod workload;

use std::env;
use std::process::{Command, exit};
use std::time::{SystemTime, UNIX_EPOCH};

use opendal::{Capability, Operator};
use report::{Backend, Run};

fn options_for(name: &str) -> (String, Vec<(String, String)>) {
    let prefix = format!("SPIKE_{}_", name.to_uppercase());
    let mut scheme = None;
    let mut options = Vec::new();
    for (key, value) in env::vars() {
        if let Some(option) = key.strip_prefix(&prefix) {
            if option == "SCHEME" {
                scheme = Some(value);
            } else {
                options.push((option.to_lowercase(), value));
            }
        }
    }
    let scheme = scheme.unwrap_or_else(|| panic!("{prefix}SCHEME is not set"));
    (scheme, options)
}

/// Joins the configured root with a folder unique to this run.
fn with_run_root(options: &mut Vec<(String, String)>) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let base = options
        .iter()
        .position(|(k, _)| k == "root")
        .map(|i| options.remove(i).1)
        .unwrap_or_default();
    let root = format!("{}/syncmax-spike-{secs}/", base.trim_end_matches('/'));
    options.push(("root".to_string(), root));
}

fn capabilities(c: Capability) -> Vec<(&'static str, bool)> {
    vec![
        ("write_with_if_not_exists", c.write_with_if_not_exists()),
        ("write_with_if_match", c.write_with_if_match()),
        ("rename_with_if_not_exists", c.rename_with_if_not_exists()),
        ("list_with_recursive", c.list_with_recursive()),
        ("list_with_start_after", c.list_with_start_after()),
        ("write_can_multi", c.write_can_multi()),
        ("delete_with_recursive", c.delete_with_recursive()),
    ]
}

async fn run_backend(name: &str) -> Backend {
    let (scheme, mut options) = options_for(name);
    with_run_root(&mut options);
    let mut backend = Backend {
        name: name.to_string(),
        scheme: scheme.clone(),
        option_keys: options.iter().map(|(k, _)| k.clone()).collect(),
        capabilities: Vec::new(),
        outcome: None,
        error: None,
    };
    eprintln!("{name}: scheme {scheme}");
    match Operator::via_iter(&scheme, options) {
        Err(e) => backend.error = Some(format!("cannot build operator: {e}")),
        Ok(op) => {
            backend.capabilities = capabilities(op.info().capability());
            match workload::run(&op).await {
                Ok(outcome) => backend.outcome = Some(outcome),
                Err(e) => backend.error = Some(format!("{:?}: {e}", e.kind())),
            }
        }
    }
    backend
}

fn commit() -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .output()
            .expect("git must be on PATH");
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout)
            .expect("git prints UTF-8")
            .trim()
            .to_string()
    };
    let hash = git(&["rev-parse", "--short", "HEAD"]);
    let dirty = !git(&["status", "--porcelain", "--", env!("CARGO_MANIFEST_DIR")]).is_empty();
    if dirty { format!("{hash}+dirty") } else { hash }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: storage-spike <output prefix> <run date> <where> <backend>...");
        exit(2);
    }
    let mut backends = Vec::new();
    for name in &args[4..] {
        backends.push(run_backend(name).await);
    }
    let failed = backends.iter().any(|b| b.error.is_some());
    let run = Run {
        date: args[2].clone(),
        commit: commit(),
        where_run: args[3].clone(),
        backends,
    };
    let prefix = &args[1];
    let json = serde_json::to_string_pretty(&run).expect("run serializes");
    std::fs::write(format!("{prefix}.json"), json + "\n").expect("write JSON");
    std::fs::write(format!("{prefix}.md"), report::markdown(&run)).expect("write Markdown");
    eprintln!("wrote {prefix}.json and {prefix}.md");
    if failed {
        eprintln!("at least one backend failed; see the report");
        exit(1);
    }
}
