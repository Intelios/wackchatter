//! The usage log: a line for each request that cost something, which TokenTrail reads. What is in it
//! and where it lies is agreed in `docs/tokentrail-integration.md`.
//!
//! There is never a word of a chat in it. It is never in the way either: a line that can't be
//! written is a line less.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use wackchatter_story::random::Random;

/// Whose request it was.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Whose<'a> {
    pub library_id: &'a str,
    /// The chat, or whatever else a few requests belong to together.
    pub session_id: &'a str,
    /// The name of the card's file, in a chat with somebody.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub character: &'a str,
}

/// What one request used.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Used {
    /// The same one the reply is saved with.
    pub id: String,
    /// When it ended.
    pub ts: String,
    pub feature: &'static str,
    pub outcome: &'static str,
    pub provider: &'static str,
    /// What the person calls the connection.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider_name: String,
    pub connection_id: String,
    pub model: String,
    /// Without what the cache had or was given.
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The part of the output that was thinking.
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// What the provider charged, when it said so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    pub duration_ms: u64,
    /// How long the first of it took to come.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<u64>,
    /// Some of the counts are our own, because the provider gave none.
    pub estimated: bool,
    pub aborted: bool,
}

#[derive(Serialize)]
struct Line<'a> {
    v: u32,
    #[serde(flatten)]
    whose: Whose<'a>,
    #[serde(flatten)]
    used: &'a Used,
}

#[derive(Debug)]
pub(crate) struct Ledger {
    /// `~/.wackchatter`. Without it nothing is written down.
    folder: Option<PathBuf>,
    /// The file is this run's alone, so that nobody else ever writes in the middle of a line.
    file: String,
}

impl Ledger {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self { folder, file: format!("{}.jsonl", Random::new().uuid()) }
    }

    pub fn add(&self, whose: Whose<'_>, used: &Used) {
        let Some(folder) = &self.folder else { return };
        let month = used.ts.get(..7).unwrap_or("unknown");
        let path = folder.join("usage").join("v2").join(month).join(&self.file);
        if let Ok(mut line) = serde_json::to_vec(&Line { v: 2, whose, used }) {
            line.push(b'\n');
            let _ = append(&path, &line);
        }
    }
}

/// Adds a line to a file only its owner can read.
fn append(path: &Path, line: &[u8]) -> std::io::Result<()> {
    let (mut folders, mut file) = (fs::DirBuilder::new(), fs::OpenOptions::new());
    folders.recursive(true);
    file.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folders.mode(0o700);
        file.mode(0o600);
    }
    folders.create(path.parent().unwrap_or(path))?;
    file.open(path)?.write_all(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(ts: &str) -> Used {
        Used {
            id: "g".into(),
            ts: ts.into(),
            feature: "chat",
            outcome: "completed",
            provider: "custom",
            provider_name: "Mine".into(),
            connection_id: "c".into(),
            model: "m".into(),
            input_tokens: 1,
            output_tokens: 2,
            reasoning_tokens: 0,
            cache_read_tokens: 3,
            cache_write_tokens: 0,
            cost_usd: None,
            duration_ms: 5,
            ttft_ms: Some(4),
            estimated: false,
            aborted: false,
        }
    }

    #[test]
    fn a_line_for_each_and_a_folder_for_each_month() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let whose = Whose { library_id: "2025-01-01T00:00:00.000Z", session_id: "s", character: "Mira.png" };
        let ledger = Ledger::new(Some(home.clone()));
        for ts in ["2026-10-31T23:59:59.999Z", "2026-11-01T00:00:00.000Z", "2026-11-02T00:00:00.000Z"] {
            ledger.add(whose, &used(ts));
        }
        let lines = |month: &str| fs::read_to_string(home.join("usage/v2").join(month).join(&ledger.file)).unwrap();
        assert_eq!((lines("2026-10").lines().count(), lines("2026-11").lines().count()), (1, 2));
        // Another app reads these names.
        assert_eq!(
            lines("2026-10"),
            concat!(
                r#"{"v":2,"library_id":"2025-01-01T00:00:00.000Z","session_id":"s","character":"Mira.png","id":"g","#,
                r#""ts":"2026-10-31T23:59:59.999Z","feature":"chat","outcome":"completed","provider":"custom","#,
                r#""provider_name":"Mine","connection_id":"c","model":"m","input_tokens":1,"output_tokens":2,"#,
                r#""reasoning_tokens":0,"cache_read_tokens":3,"cache_write_tokens":0,"duration_ms":5,"ttft_ms":4,"#,
                r#""estimated":false,"aborted":false}"#,
                "\n"
            )
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(home.join("usage/v2/2026-10")), 0o700);
            assert_eq!(mode(home.join("usage/v2/2026-10").join(&ledger.file)), 0o600);
        }
        Ledger::new(None).add(whose, &used("2026-10-31T00:00:00.000Z"));
    }
}
