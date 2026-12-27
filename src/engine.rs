//! Running SQL: the engine is a program on this machine, a script goes in, JSON lines come out.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::ast::Program;
use crate::db::{About, Db};
use crate::refresh::{HELD, STOPPED};

pub struct Engine {
    pub d: Db,
    /// the DuckDB file, or the folder of `clickhouse local`
    pub db: String,
    /// only look: several may read one file at a time
    pub read: bool,
    /// what the programs say every session begins with
    pub session: String,
}

/// What an engine says about an error, without the place in a script that nobody has seen.
pub fn first_words(error: &str) -> String {
    let line = error.lines().find(|l| l.contains("Error") || l.contains("Exception")).or(error.lines().next()).unwrap_or_default();
    line.chars().take(400).collect()
}

impl Engine {
    pub fn on(d: Db, db: &str, read: bool, p: &Program) -> Engine {
        Engine { d, db: db.into(), read, session: p.session(d.about().word) }
    }

    /// An empty database in memory.
    pub fn small(d: Db, p: &Program) -> Engine {
        Engine::on(d, d.about().memory, false, p)
    }

    /// Run statements in one session; the rows of all SELECTs come back in order.
    pub fn run(&self, script: &str) -> Result<Vec<Value>, String> {
        self.d.run(&self.db, self.read, &(self.session.clone() + script))
    }
}

/// What a program of this machine answers to a script: one line of JSON for each row.
pub fn answers(about: &About, args: &[&str], script: String) -> Result<Vec<Value>, String> {
    let (name, var) = (about.program, about.variable);
    let program = std::env::var(var).unwrap_or(name.into());
    // a time without a zone is UTC, wherever this runs
    let mut child = Command::new(&program)
        .args(args)
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start `{program}` ({e}): install it, or say where it is with {var}=/path/to/{name}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = writer.join();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let mut rows: Vec<Value> = String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with('{')).filter_map(|l| serde_json::from_str(l).ok()).collect();
    if !out.status.success() || err.contains("Error") {
        // stopped by the script itself: what it said before is the reason
        if !err.contains(&format!("{}{STOPPED}", about.raised)) {
            return Err(err);
        }
        rows.push(serde_json::json!({ HELD: "stop" }));
    }
    Ok(rows)
}
