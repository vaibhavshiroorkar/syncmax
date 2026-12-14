//! The cloud-peer workload: write packs, list them, read them back, append
//! change-log entries, and check the behaviours the engine will rely on.

use std::collections::BTreeSet;
use std::future::IntoFuture;
use std::time::{Duration, Instant};

use opendal::{Buffer, ErrorKind, Operator};
use serde::Serialize;

pub const PACKS: usize = 8;
pub const PACK_BYTES: usize = 8 * 1024 * 1024;
pub const LOGS: usize = 100;
pub const LOG_BYTES: usize = 1024;
const ATTEMPTS: u32 = 5;

pub fn seeded_bytes(label: &str, len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    blake3::Hasher::new()
        .update(label.as_bytes())
        .finalize_xof()
        .fill(&mut out);
    out
}

/// Pack path as the cloud peer lays it out: packs/<xx>/<id>.pack.
pub fn pack_path(i: usize) -> String {
    let id = blake3::hash(format!("pack {i}, seed 42").as_bytes()).to_hex();
    format!("packs/{}/{}.pack", &id[..2], &id[..32])
}

fn log_path(seq: usize) -> String {
    format!("logs/device-a/{seq:08}.log")
}

/// Timings of one step: every successful call, plus retried failures.
#[derive(Serialize)]
pub struct Step {
    pub name: &'static str,
    pub bytes: usize,
    pub retries: u32,
    pub ms: Vec<f64>,
}

impl Step {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            bytes: 0,
            retries: 0,
            ms: Vec::new(),
        }
    }

    /// Runs `call`, retrying temporary errors (rate limits among them) with
    /// backoff. Each retry is counted: on a real provider that count is the
    /// rate-limit signal this spike is after.
    async fn run<T, F, Fut>(&mut self, mut call: F) -> opendal::Result<T>
    where
        F: FnMut() -> Fut,
        Fut: IntoFuture<Output = opendal::Result<T>>,
    {
        let mut backoff = Duration::from_millis(250);
        for attempt in 1..=ATTEMPTS {
            let t = Instant::now();
            match call().into_future().await {
                Ok(v) => {
                    self.ms.push(t.elapsed().as_secs_f64() * 1000.0);
                    return Ok(v);
                }
                Err(e) if e.is_temporary() && attempt < ATTEMPTS => {
                    self.retries += 1;
                    eprintln!("  {}: retry {attempt} after {:?}: {e}", self.name, e.kind());
                    tokio::time::sleep(backoff).await;
                    backoff *= 2;
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!("the last attempt returns")
    }
}

#[derive(Serialize)]
pub struct Check {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

fn check(name: &'static str, passed: bool, detail: String) -> Check {
    Check {
        name,
        passed,
        detail,
    }
}

#[derive(Serialize, Default)]
pub struct Outcome {
    pub steps: Vec<Step>,
    pub checks: Vec<Check>,
}

pub async fn run(op: &Operator) -> opendal::Result<Outcome> {
    let mut out = Outcome::default();
    let packs: Vec<(String, Vec<u8>)> = (0..PACKS)
        .map(|i| {
            (
                pack_path(i),
                seeded_bytes(&format!("pack body {i}"), PACK_BYTES),
            )
        })
        .collect();

    let mut write = Step::new("write 8 MiB pack");
    for (path, body) in &packs {
        write
            .run(|| op.write(path, Buffer::from(body.clone())))
            .await?;
        write.bytes += body.len();
    }
    out.steps.push(write);

    let mut list = Step::new("list packs/, recursive");
    let entries = list.run(|| op.list_with("packs/").recursive(true)).await?;
    let found: BTreeSet<String> = entries
        .iter()
        .filter(|e| e.path().ends_with(".pack"))
        .map(|e| e.path().to_string())
        .collect();
    let wanted: BTreeSet<String> = packs.iter().map(|(p, _)| p.clone()).collect();
    out.checks.push(check(
        "recursive list returns exactly the packs written",
        found == wanted,
        format!(
            "{} of {} found, {} entries listed",
            found.len(),
            wanted.len(),
            entries.len()
        ),
    ));
    out.steps.push(list);

    let mut read = Step::new("read 8 MiB pack");
    let mut intact = 0;
    for (path, body) in &packs {
        let got = read.run(|| op.read(path)).await?;
        read.bytes += got.len();
        intact += usize::from(blake3::hash(&got.to_vec()) == blake3::hash(body));
    }
    out.checks.push(check(
        "packs read back byte for byte",
        intact == PACKS,
        format!("{intact} of {PACKS} intact"),
    ));
    out.steps.push(read);

    let mut append = Step::new("write 1 KiB log entry");
    for seq in 0..LOGS {
        let body = seeded_bytes(&format!("log {seq}"), LOG_BYTES);
        let path = log_path(seq);
        append
            .run(|| op.write(&path, Buffer::from(body.clone())))
            .await?;
        append.bytes += LOG_BYTES;
    }
    out.steps.push(append);

    let mut list_logs = Step::new("list logs/device-a/");
    let logs = list_logs.run(|| op.list("logs/device-a/")).await?;
    let count = logs.iter().filter(|e| e.path().ends_with(".log")).count();
    out.checks.push(check(
        "log listing shows every entry",
        count == LOGS,
        format!("{count} of {LOGS}"),
    ));
    out.steps.push(list_logs);

    out.checks.push(create_only_check(op).await);
    out.checks.push(missing_is_not_found(op).await);

    let mut delete = Step::new("delete everything, recursive");
    delete
        .run(|| op.delete_with("packs/").recursive(true))
        .await?;
    delete
        .run(|| op.delete_with("logs/").recursive(true))
        .await?;
    out.steps.push(delete);
    Ok(out)
}

/// Two devices must never overwrite each other's log entry, so the engine
/// needs "create only if absent". Write the same new path twice.
async fn create_only_check(op: &Operator) -> Check {
    let path = "logs/device-a/create-only.log";
    let name = "second create-only write to one path is refused";
    let first = op.write_with(path, vec![1u8]).if_not_exists(true).await;
    if let Err(e) = first {
        return check(
            name,
            false,
            format!("first write failed: {:?}: {e}", e.kind()),
        );
    }
    match op.write_with(path, vec![2u8]).if_not_exists(true).await {
        Err(e) if e.kind() == ErrorKind::ConditionNotMatch => {
            check(name, true, "ConditionNotMatch".to_string())
        }
        Err(e) => check(name, false, format!("{:?}: {e}", e.kind())),
        Ok(_) => check(
            name,
            false,
            "second write succeeded: the entry was overwritten".to_string(),
        ),
    }
}

async fn missing_is_not_found(op: &Operator) -> Check {
    let result = op.stat("packs/none/missing.pack").await;
    let passed = matches!(&result, Err(e) if e.kind() == ErrorKind::NotFound);
    let detail = match result {
        Ok(_) => "stat succeeded".to_string(),
        Err(e) => format!("{:?}", e.kind()),
    };
    check("stat of a missing pack says NotFound", passed, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_paths_are_stable_and_distinct() {
        assert_eq!(pack_path(0), pack_path(0));
        let all: BTreeSet<String> = (0..PACKS).map(pack_path).collect();
        assert_eq!(all.len(), PACKS);
        assert!(pack_path(3).starts_with("packs/") && pack_path(3).ends_with(".pack"));
    }

    #[tokio::test]
    async fn workload_passes_on_local_fs() {
        let dir = std::env::temp_dir().join(format!("storage-spike-test-{}", std::process::id()));
        let root = dir.to_string_lossy().to_string();
        let op = Operator::via_iter("fs", [("root".to_string(), root)]).unwrap();
        let out = run(&op).await.unwrap();
        let failed: Vec<&Check> = out
            .checks
            .iter()
            .filter(|c| !c.passed && !c.name.starts_with("second create-only"))
            .collect();
        assert!(
            failed.is_empty(),
            "{}",
            serde_json::to_string(&failed).unwrap()
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
