//! Formulas as text for a solver, and the solver: a program on this machine that looks for values that make a formula false.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub fn and(all: impl IntoIterator<Item = String>) -> String {
    joined("and", "false", "true", all)
}

pub fn or(all: impl IntoIterator<Item = String>) -> String {
    joined("or", "true", "false", all)
}

/// `wins` decides alone, `idle` says nothing.
fn joined(word: &str, wins: &str, idle: &str, all: impl IntoIterator<Item = String>) -> String {
    let mut out: Vec<String> = vec![];
    for x in all {
        if x == wins {
            return x;
        }
        if x != idle && !out.contains(&x) {
            out.push(x);
        }
    }
    match out.len() {
        0 => idle.into(),
        1 => out.remove(0),
        _ => format!("({word} {})", out.join(" ")),
    }
}

pub fn not(a: &str) -> String {
    match a {
        "true" => "false".into(),
        "false" => "true".into(),
        _ => a.strip_prefix("(not ").and_then(|x| x.strip_suffix(')')).map_or(format!("(not {a})"), str::to_string),
    }
}

pub fn implies(a: &str, b: &str) -> String {
    match (a, b) {
        ("true", _) => b.into(),
        ("false", _) | (_, "true") => "true".into(),
        _ => format!("(=> {a} {b})"),
    }
}

pub fn ite(c: &str, a: &str, b: &str) -> String {
    match c {
        "true" => a.into(),
        "false" => b.into(),
        _ if a == b => a.into(),
        _ => match (a, b) {
            ("true", _) => or([c.into(), b.into()]),
            ("false", _) => and([not(c), b.into()]),
            (_, "true") => or([not(c), a.into()]),
            (_, "false") => and([c.into(), a.into()]),
            _ => format!("(ite {c} {a} {b})"),
        },
    }
}

pub fn same(a: &str, b: &str) -> String {
    match (a, b) {
        _ if a == b => "true".into(),
        ("true", x) | (x, "true") => x.into(),
        ("false", x) | (x, "false") => not(x),
        _ => format!("(= {a} {b})"),
    }
}

pub fn apply(f: &str, args: &[String]) -> String {
    if args.is_empty() { f.to_string() } else { format!("({f} {})", args.join(" ")) }
}

/// The value of a written number: `5`, `5.0`, `(- 5.0)`.
pub fn numeral(t: &str) -> Option<f64> {
    match t.strip_prefix("(- ").and_then(|x| x.strip_suffix(')')) {
        Some(x) => x.parse::<f64>().ok().map(|n| -n),
        None => t.parse().ok(),
    }
}

/// A number as a solver reads it: no sign in front, a point where it is not whole.
pub fn number(n: &str, whole: bool) -> String {
    let (minus, n) = n.strip_prefix('-').map_or((false, n), |n| (true, n));
    let n = if whole || n.contains('.') { n.to_string() } else { format!("{n}.0") };
    if minus { format!("(- {n})") } else { n }
}

pub struct Solver {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    pub asked: usize,
}

impl Solver {
    /// Nothing where no solver is installed: then nothing is proven, only tried.
    pub fn start() -> Option<Solver> {
        let mut child = Command::new(std::env::var("Z3").unwrap_or("z3".into())).args(["-in", "-smt2"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        let mut s = Solver { child, to, from, asked: 0 };
        // a question that is not answered in a moment is answered by nobody in a check that people wait for
        s.to.write_all(b"(set-option :timeout 1500)\n(declare-sort U 0)\n").ok()?;
        Some(s)
    }

    /// Can all of this be true at once? `Some(false)`: no, whatever the values. None: it does not know.
    pub fn possible(&mut self, script: &str) -> Option<bool> {
        self.asked += 1;
        let tell = std::env::var("TELL").is_ok_and(|t| t == "2");
        if tell {
            eprintln!("{script}");
        }
        self.to.write_all(format!("(push)\n{script}(check-sat)\n(pop)\n(echo \"end\")\n").as_bytes()).ok()?;
        self.to.flush().ok()?;
        let (mut said, mut wrong) = (None, false);
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            match line.trim() {
                "end" => break,
                "sat" => said = Some(true),
                "unsat" => said = Some(false),
                l if l.starts_with("(error") => {
                    // a formula that was not understood is missing: whatever comes out says nothing
                    if tell || std::env::var("TELL").is_ok() {
                        eprintln!("{l}");
                    }
                    wrong = true;
                }
                _ => (),
            }
        }
        if tell {
            eprintln!("-> {said:?}");
        }
        said.filter(|_| !wrong)
    }
}

impl Drop for Solver {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
