//! Ignore patterns: paths this device leaves out of a folder (D28).
//!
//! Patterns use gitignore syntax (the `ignore` crate's matcher, as used
//! by ripgrep): `*.tmp` anywhere, `/build` at the top only, `logs/` for
//! directories only, `!keep.tmp` to take a file back. A later pattern
//! overrides an earlier one. Matching ignores case, because one folder
//! syncs between Windows (case-insensitive) and phones (case-sensitive).
//!
//! As in git, nothing inside an ignored directory can be taken back with
//! `!`. The walk skips such a directory without listing it, and
//! [`Ignores::is_ignored`] gives the same answer for every path under it,
//! so a scan and an incoming change can never disagree about a path.

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use syncmax_fs::Fs;
pub use syncmax_index::IgnoreSettings;
use syncmax_index::Index;
use syncmax_types::{Entry, Mtime, marked_dir};

use crate::decide::parse_conflict_name;
use crate::{Engine, Error, Result, ScanReport};

/// System junk left out while [`IgnoreSettings::defaults`] is on: files an
/// OS or an office suite makes next to the user's own, which mean nothing
/// on another device.
pub const DEFAULT_PATTERNS: [&str; 12] = [
    // macOS: folder view settings, resource forks, index and trash.
    ".DS_Store",
    "._*",
    ".Spotlight-V100/",
    ".Trashes/",
    ".fseventsd/",
    // Windows: thumbnail caches, folder settings, recycle bin.
    "Thumbs.db",
    "ehthumbs.db",
    "desktop.ini",
    "$RECYCLE.BIN/",
    "System Volume Information/",
    // Lock files of an open document (Microsoft Office, LibreOffice).
    "~$*",
    ".~lock.*#",
];

/// A compiled set of ignore settings.
#[derive(Clone, Debug)]
pub struct Ignores {
    settings: IgnoreSettings,
    matcher: Gitignore,
}

impl Default for Ignores {
    fn default() -> Self {
        Self::new(IgnoreSettings::default()).expect("the default patterns compile")
    }
}

impl Ignores {
    /// Compile `settings`. The error names the first pattern that is not
    /// valid, for the person who typed it.
    pub fn new(settings: IgnoreSettings) -> std::result::Result<Self, String> {
        let mut b = GitignoreBuilder::new("");
        b.case_insensitive(true)
            .map_err(|e| format!("ignore patterns: {e}"))?;
        let defaults = settings.defaults.then_some(&DEFAULT_PATTERNS[..]);
        for line in defaults.into_iter().flatten().copied() {
            b.add_line(None, line)
                .map_err(|e| format!("default pattern {line}: {e}"))?;
        }
        for line in &settings.patterns {
            if line.contains(['\n', '\r']) {
                return Err("A pattern cannot hold a line break.".into());
            }
            b.add_line(None, line)
                .map_err(|e| format!("Pattern \"{line}\" is not valid: {e}"))?;
        }
        let matcher = b.build().map_err(|e| format!("ignore patterns: {e}"))?;
        Ok(Self { settings, matcher })
    }

    /// Nothing is ignored: the simulator's final check and tests use it.
    pub fn none() -> Self {
        Self::new(IgnoreSettings {
            patterns: Vec::new(),
            defaults: false,
        })
        .expect("no patterns compile")
    }

    pub fn settings(&self) -> &IgnoreSettings {
        &self.settings
    }

    /// True if the directory `dir` (folder-relative, `/` separators) or
    /// one of its parents is ignored: everything under it is.
    pub fn dir_ignored(&self, dir: &str) -> bool {
        self.ancestor_ignored(dir) || self.matcher.matched(dir, true).is_ignore()
    }

    /// True if the file at `path` is ignored, by its own name or by a
    /// directory it is in. A conflict copy is ignored exactly when the file
    /// it copies is, whatever its own name matches: rule 4 always gets its
    /// copy, and the copy syncs like the original. A folder's entry (D57)
    /// goes by the folder: what it is called means nothing to a pattern.
    pub fn is_ignored(&self, path: &str) -> bool {
        if let Some(dir) = marked_dir(path) {
            return self.dir_ignored(dir);
        }
        let original = parse_conflict_name(path);
        let path = original.as_ref().map_or(path, |(p, _)| p.as_str());
        self.ancestor_ignored(path) || self.matcher.matched(path, false).is_ignore()
    }

    fn ancestor_ignored(&self, path: &str) -> bool {
        path.match_indices('/')
            .any(|(i, _)| self.matcher.matched(&path[..i], true).is_ignore())
    }
}

impl<F: Fs> Engine<F> {
    pub fn ignores(&self) -> &Ignores {
        &self.ignores
    }

    /// Change what this device leaves out of the folder (D28), in one
    /// transaction with what it implies, so a crash cannot split them.
    ///
    /// A path that becomes ignored keeps its file here and its last
    /// version in the index; nothing is deleted anywhere. A change kept
    /// here under receive only (D27) that the ignore held back goes out
    /// now if the direction allows it. Scan next (the app does): a path
    /// that stops being ignored then meets any waiting remote version
    /// through the usual conflict rules. Until that scan, the executor's
    /// own disk check holds back a version that would replace a local
    /// change it has not seen.
    pub fn set_ignores(&mut self, settings: IgnoreSettings, _now: Mtime) -> Result<ScanReport> {
        let ignores = Ignores::new(settings).map_err(Error::Refused)?;
        for path in self.fetch.jobs.keys().cloned().collect::<Vec<_>>() {
            if ignores.is_ignored(&path) {
                self.abort_job(&path)?;
            }
        }
        let mut released = Vec::new();
        self.ix.tx(|ix| -> Result<()> {
            ix.set_ignore_settings(ignores.settings())?;
            ix.clear_ignored_holds()?;
            hold_ignored(ix, &ignores)?;
            if !self.receiving_only() {
                released = self.release_private(&ignores)?;
            }
            Ok(())
        })?;
        self.ignores = ignores;
        self.guard_waiting = None;
        self.fetch.stalled.clear();
        self.rescan = true;
        Ok(self.local_report(released))
    }

    /// Record each private row (D27) outside `ignores` as a new shared
    /// version. A private row under an ignored path stays private: it
    /// goes out once the path stops being ignored.
    pub(crate) fn release_private(&self, ignores: &Ignores) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        for row in self.ix.private_rows()? {
            if ignores.is_ignored(&row.entry.path) {
                continue;
            }
            let mut e = row.entry;
            e.version = e.version.bumped(self.cfg.device);
            self.ix
                .put_file(&e, None, None, &self.ix.file_chunks(row.id)?)?;
            out.push(e);
        }
        Ok(out)
    }
}

/// Hold back every waiting remote version of an ignored path: it is not
/// applied, fetched or counted by the mass-change guard while ignored.
pub(crate) fn hold_ignored(ix: &Index, ignores: &Ignores) -> syncmax_index::Result<()> {
    for n in ix.needs(i64::MAX as usize)? {
        if ignores.is_ignored(&n.entry.path) {
            ix.hold_ignored_need(n.id)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(patterns: &[&str]) -> Ignores {
        Ignores::new(IgnoreSettings {
            patterns: patterns.iter().map(|p| p.to_string()).collect(),
            defaults: false,
        })
        .unwrap()
    }

    #[test]
    fn gitignore_patterns_match_names_anchors_and_directories() {
        let ig = with(&[
            "*.tmp",
            "node_modules",
            "/build",
            "logs/",
            "# a comment",
            "",
        ]);
        assert!(ig.is_ignored("a.tmp"));
        assert!(ig.is_ignored("deep/er/a.TMP"));
        assert!(ig.is_ignored("app/node_modules/x/y.js"));
        assert!(ig.is_ignored("build/out.o"));
        assert!(!ig.is_ignored("src/build/out.o"));
        assert!(ig.is_ignored("a/logs/today.txt"));
        assert!(!ig.is_ignored("logs"), "logs/ matches directories only");
        assert!(!ig.is_ignored("a.txt"));
        assert!(!ig.is_ignored("# a comment"));
        assert!(ig.dir_ignored("app/node_modules"));
        assert!(!ig.dir_ignored("app"));
    }

    #[test]
    fn a_later_pattern_takes_a_file_back_but_not_inside_an_ignored_directory() {
        let ig = with(&["*.log", "!keep.log", "cache/", "!cache/keep.txt"]);
        assert!(ig.is_ignored("x.log"));
        assert!(!ig.is_ignored("keep.log"));
        assert!(ig.is_ignored("cache/keep.txt"));
        let ig = with(&["!keep.log", "*.log"]);
        assert!(ig.is_ignored("keep.log"), "the last match wins, as in git");
    }

    #[test]
    fn defaults_cover_system_junk_and_can_be_turned_off() {
        let on = Ignores::default();
        for p in [
            "Thumbs.db",
            "a/.DS_Store",
            "x/desktop.ini",
            "~$report.docx",
            "._photo.jpg",
        ] {
            assert!(on.is_ignored(p), "{p}");
        }
        assert!(on.is_ignored("$RECYCLE.BIN/S-1/x"));
        assert!(!on.is_ignored("report.docx"));
        assert!(!Ignores::none().is_ignored("Thumbs.db"));
    }

    #[test]
    fn a_conflict_copy_follows_the_file_it_copies() {
        let ig = with(&["*.txt", "!a.txt", "h.doc"]);
        assert!(!ig.is_ignored("a (conflict, Pixel 9, 2026-12-14 1032).txt"));
        assert!(!ig.is_ignored("a (conflict, Pixel 9, 2026-12-14 1032) 2.txt"));
        assert!(ig.is_ignored("b (conflict, Pixel 9, 2026-12-14 1032).txt"));
        assert!(ig.is_ignored("d/h (conflict, PC, 2026-12-14 1032).doc"));
    }

    #[test]
    fn a_bad_pattern_is_refused_with_its_text() {
        let err = Ignores::new(IgnoreSettings {
            patterns: vec!["ok".into(), "[z-a".into()],
            defaults: true,
        })
        .unwrap_err();
        assert!(err.contains("[z-a"), "{err}");
        assert!(
            Ignores::new(IgnoreSettings {
                patterns: vec!["a\nb".into()],
                defaults: false,
            })
            .is_err()
        );
    }
}
