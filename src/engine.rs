//! The engine: a DuckDB process that lives in memory. It evaluates the user's own SQL, so nothing about SQL is reimplemented here.
use serde_json::Value;
use std::io::{BufRead, BufReader, PipeReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type Res<T> = Result<T, String>;

pub struct Engine {
    id: u32,
    began: Instant,
    child: Arc<Mutex<Child>>,
    input: ChildStdin,
    output: BufReader<PipeReader>,
    busy: Arc<Mutex<Option<Instant>>>, // since when it has been working on a statement
}

const DONE: &str = "sin: done";

/// Some SQL never ends on some data, and nobody wants to wait for that.
pub static LONG: AtomicU64 = AtomicU64::new(60); // seconds

/// A key made of forty columns is one long expression, and in its tree every `||` lies inside the next one. DuckDB takes a thousand of them.
fn deep(text: &str) -> Res<Value> {
    let mut tree = serde_json::Deserializer::from_str(text);
    tree.disable_recursion_limit();
    tree.into_iter().next().ok_or("nothing")?.map_err(|e| e.to_string())
}

/// A thread that has room for such a tree. What is not used costs nothing.
pub fn roomy() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(1 << 28)
}

impl Engine {
    /// Starts DuckDB. Nothing outside its memory can be read or written, whatever the SQL says.
    pub fn start() -> Res<Engine> {
        let mut engine = Engine::open(Path::new("."))?;
        // `perfect_ht_threshold`: DuckDB would give the groups of a small table in the order of their keys, and so another row would win a tie
        // in one database alone than among all of them at once. `projection_placement`: it thinks for seconds about a table with a hundred
        // columns, and older versions do not have it
        let slow = "select name from duckdb_optimizers() where name = 'projection_placement'";
        if !engine.ask(slow)?.is_empty() {
            engine.ask("set disabled_optimizers = 'projection_placement'")?;
        }
        engine.ask(
            "set timezone = 'UTC'; set threads = 1; set memory_limit = '2GB'; set temp_directory = ''; set preserve_insertion_order = true;
             set enable_external_access = false; set perfect_ht_threshold = 0; set lock_configuration = true;
             create schema sin;",
        )?;
        Ok(engine)
    }

    /// Starts DuckDB in a folder where it may read files. It loads no extensions, and without them it cannot reach the network.
    pub fn open(folder: &Path) -> Res<Engine> {
        let tool = std::env::var("DUCKDB").unwrap_or_else(|_| "duckdb".into());
        // errors go into the same pipe as rows, so they arrive in the order in which they happened
        let (output, both) = std::io::pipe().map_err(|e| e.to_string())?;
        let mut child = Command::new(&tool)
            .args(["-init", "/dev/null", ":memory:"])
            .current_dir(folder)
            .env("DUCKDB_AGENT_MODE", "0") // an agent in the shell must not change what DuckDB prints
            .stdin(Stdio::piped())
            .stdout(both.try_clone().map_err(|e| e.to_string())?)
            .stderr(both)
            .spawn()
            .map_err(|e| {
                format!("cannot start `{tool}`: {e}\nInstall DuckDB (https://duckdb.org/install) or set DUCKDB to its path.")
            })?;
        let (input, id) = (child.stdin.take().unwrap(), child.id());
        let (child, busy) = (Arc::new(Mutex::new(child)), Arc::new(Mutex::new(None::<Instant>)));
        let (watched, since) = (Arc::downgrade(&child), Arc::clone(&busy));
        std::thread::spawn(move || {
            while let Some(child) = watched.upgrade() {
                if since.lock().unwrap().is_some_and(|since| since.elapsed().as_secs() > LONG.load(Relaxed)) {
                    let _ = child.lock().unwrap().kill();
                }
                drop(child);
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let mut engine = Engine { id, began: Instant::now(), child, input, output: BufReader::new(output), busy };
        engine.ask(".mode jsonlines")?;
        engine.ask("set autoinstall_known_extensions = false; set autoload_known_extensions = false")?;
        Ok(engine)
    }

    /// Runs statements and returns the rows of all of them, or the first error.
    pub fn ask(&mut self, sql: &str) -> Res<Vec<Value>> {
        *self.busy.lock().unwrap() = Some(Instant::now());
        let answer = self.answer(sql);
        *self.busy.lock().unwrap() = None;
        answer
    }

    fn answer(&mut self, sql: &str) -> Res<Vec<Value>> {
        writeln!(self.input, "{sql}\n;\n.print {DONE}").and_then(|()| self.input.flush()).map_err(|_| self.last_words())?;
        let (mut rows, mut said, mut line) = (vec![], vec![], String::new());
        loop {
            line.clear();
            if self.output.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err(self.last_words());
            }
            match line.trim_end() {
                DONE if said.is_empty() => return Ok(rows),
                DONE => return Err(clear(said.join("\n"))),
                text if text.starts_with('{') => match deep(text) {
                    Ok(row) => rows.push(row),
                    Err(e) => said.push(format!("DuckDB printed no JSON: {e}")),
                },
                "" => {}
                text => said.push(text.to_string()),
            }
        }
    }

    /// How long this thread and its DuckDB have worked. On a computer with much other work they mostly wait for their turn, and what is found
    /// must not depend on that. Where the system does not count it, this is the time that has passed.
    pub fn worked(&self) -> Duration {
        // in hundredths of a second, after the name of the program, which may contain anything
        let count = |whose: &str| {
            let all = std::fs::read_to_string(format!("/proc/{whose}/stat")).ok()?;
            all.rsplit_once(')')?.1.split_whitespace().skip(11).take(2).map(|n| n.parse::<u64>().ok()).sum::<Option<u64>>()
        };
        let both = count("thread-self").zip(count(&self.id.to_string()));
        both.map_or_else(|| self.began.elapsed(), |(here, there)| Duration::from_millis(10 * (here + there)))
    }

    fn last_words(&mut self) -> String {
        let long = LONG.load(Relaxed);
        if self.busy.lock().unwrap().is_some_and(|since| since.elapsed().as_secs() > long) {
            return format!("DuckDB has worked on one statement for more than {long} seconds");
        }
        format!(
            "DuckDB stopped ({})",
            self.child.lock().unwrap().wait().map_or_else(|e| e.to_string(), |status| status.to_string())
        )
    }
}

/// The only table that is not there in the lab is one that dbt does not know about.
fn clear(said: String) -> String {
    if said.contains("could not allocate") || said.contains("Out of Memory") {
        return "DuckDB needs more than 2 GB of memory for it".into();
    }
    if said.contains("column \"rowid\" not found") {
        return "it asks for rowid, the place of a row in its table, and that can be another one after every build".into();
    }
    let name =
        said.lines().next().and_then(|first| Some(first.split_once("Table with name ")?.1.split_once(" does not exist")?.0));
    name.map_or(said.clone(), |name| format!("it reads {name}, which dbt does not know: make it a source"))
}

impl Drop for Engine {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}
