//! The app's log (G10): `<home>/logs/syncmax.log`, and the one before it.
//! At most twice [`MAX_BYTES`] on disk. Stays on this device; only
//! [`cleaned`] lines go into a report.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use syncmax_types::time::utc_parts;

pub(crate) const LOGS_DIR: &str = "logs";
const NOW: &str = "syncmax.log";
const BEFORE: &str = "syncmax.1.log";
const MAX_BYTES: u64 = 1024 * 1024;

/// Between the fixed text of a line and its private detail.
const SEP: &str = " | ";

/// Write Syncmax's log lines under `home` from now on, and pass each to
/// `also` (Android's logcat). The first home in a process wins; returns
/// whether this was it.
pub fn log_to_file(home: &Path, also: impl Fn(&str) + Send + Sync + 'static) -> bool {
    let file = LogFile {
        dir: home.join(LOGS_DIR),
        writing: Mutex::new(()),
    };
    syncmax_types::log::set_sink(move |what, detail| {
        let text = line(syncmax_daemon::folder::now(), what, detail);
        also(&text);
        if let Err(e) = file.append(&text, MAX_BYTES) {
            // Nowhere better to say it.
            eprintln!("syncmax: cannot write the log: {e}; {text}");
        }
    })
}

/// Opened for each line: lines are rare, and Erase can then remove the
/// folder on Windows, where an open file blocks that.
struct LogFile {
    dir: PathBuf,
    writing: Mutex<()>,
}

impl LogFile {
    fn append(&self, line: &str, max: u64) -> io::Result<()> {
        let _one = self.writing.lock().expect("log lock");
        fs::create_dir_all(&self.dir)?;
        let now = self.dir.join(NOW);
        if fs::metadata(&now).is_ok_and(|m| m.len() >= max) {
            fs::rename(&now, self.dir.join(BEFORE))?;
        }
        let mut f = OpenOptions::new().create(true).append(true).open(now)?;
        f.write_all(format!("{line}\n").as_bytes())
    }
}

/// `2026-12-24T09:30:05Z a link closed | 3fa9...: timed out`. Always one
/// line: a file name may hold a line break, and the rest of it would read
/// as a line of its own.
fn line(ns: i64, what: &str, detail: &str) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(ns);
    let stamp = format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z");
    let text = if detail.is_empty() {
        format!("{stamp} {what}")
    } else {
        format!("{stamp} {what}{SEP}{detail}")
    };
    text.replace(|c: char| c.is_control(), " ")
}

/// A log line without its private detail; an OS error number is kept.
/// None for anything that is not a line this module wrote.
pub(crate) fn cleaned(line: &str) -> Option<String> {
    let stamp = line.get(..21)?;
    let shaped = stamp.bytes().zip("0000-00-00T00:00:00Z ".bytes());
    if !shaped.into_iter().all(|(c, want)| match want {
        b'0' => c.is_ascii_digit(),
        _ => c == want,
    }) {
        return None;
    }
    match line.split_once(SEP) {
        None => Some(line.to_string()),
        Some((fixed, detail)) => Some(match os_error(detail) {
            Some(n) => format!("{fixed} (os error {n})"),
            None => fixed.to_string(),
        }),
    }
}

/// The number in `(os error 32)`, as Rust prints an OS error.
pub(crate) fn os_error(detail: &str) -> Option<u32> {
    let (_, rest) = detail.rsplit_once("(os error ")?;
    rest.split_once(')')?.0.parse().ok()
}

/// The last `n` lines, oldest first, cleaned.
pub(crate) fn tail(home: &Path, n: usize) -> io::Result<Vec<String>> {
    let mut lines = Vec::new();
    for name in [BEFORE, NOW] {
        match fs::read(home.join(LOGS_DIR).join(name)) {
            // Lossy: a crash can leave bytes that are not text.
            Ok(b) => lines.extend(String::from_utf8_lossy(&b).lines().filter_map(cleaned)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let skip = lines.len().saturating_sub(n);
    Ok(lines.split_off(skip))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: i64 = 1_797_244_325 * 1_000_000_000;

    #[test]
    fn a_cleaned_line_keeps_the_fixed_text_and_the_os_error_only() {
        let l = line(
            AT,
            "placing a file failed",
            "Taxes | 2025.pdf: denied (os error 5)",
        );
        assert_eq!(
            l,
            "2026-12-14T10:32:05Z placing a file failed | Taxes | 2025.pdf: denied (os error 5)"
        );
        assert_eq!(
            cleaned(&l).unwrap(),
            "2026-12-14T10:32:05Z placing a file failed (os error 5)"
        );
        let plain = line(AT, "stopping", "");
        assert_eq!(cleaned(&plain).unwrap(), "2026-12-14T10:32:05Z stopping");
        // Not a number after "os error": a file can be called that.
        let odd = line(AT, "x", "(os error secret)");
        assert_eq!(cleaned(&odd).unwrap(), "2026-12-14T10:32:05Z x");
    }

    #[test]
    fn a_line_break_in_a_name_cannot_start_a_line_of_its_own() {
        let l = line(AT, "x", "a\n2026-12-14T10:32:05Z secret\r\nb");
        assert_eq!(l.lines().count(), 1);
        assert_eq!(cleaned(&l).unwrap(), "2026-12-14T10:32:05Z x");
        for not_ours in ["", "secret", "2026-12-14 10:32:05 secret", "\0\0\0"] {
            assert_eq!(cleaned(not_ours), None, "{not_ours:?}");
        }
    }

    #[test]
    fn the_log_keeps_two_files_and_the_tail_reads_across_them() {
        let tmp = tempfile::tempdir().unwrap();
        let log = LogFile {
            dir: tmp.path().join(LOGS_DIR),
            writing: Mutex::new(()),
        };
        assert!(tail(tmp.path(), 5).unwrap().is_empty());
        for i in 0..10 {
            // 33 bytes a line, so a file is full after four.
            log.append(&line(AT, &format!("event {i}"), "abc"), 120)
                .unwrap();
        }
        let files = fs::read_dir(&log.dir).unwrap().count();
        assert_eq!(files, 2);
        let got = tail(tmp.path(), 5).unwrap();
        let want: Vec<String> = (5..10)
            .map(|i| format!("2026-12-14T10:32:05Z event {i}"))
            .collect();
        assert_eq!(got, want);
    }
}
