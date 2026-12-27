//! `review`: everything a person needs to say yes to a change, and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::card::{self, Card, Move};
use crate::check::{Checker, kept};
use crate::engine::Engine;
use crate::fault::Files;
use crate::held::{self, Passes};
use crate::precedent;
use crate::prove::{Proof, Prover};
use crate::sentences::{Change, Sentence, changes, sentences, show, stale};
use crate::show::fingerprint;
use crate::db::Db;
use crate::sql::Gen;

/// One program: as read, and finished.
pub struct Side {
    pub files: Files,
    pub raw: Program,
    pub done: Program,
}

/// Another way to read the request, handed in as a whole program by somebody who has seen the request.
struct Other {
    no: usize,
    /// its own words, if it brought some
    words: Option<String>,
    /// what is said there instead
    said: String,
    title: String,
    card: Card,
    moves: Vec<Move>,
}

enum Outcome {
    /// not sound, or the same numbers in every tiny database: not another reading
    Dropped(String),
    Open(Box<Other>),
}

/// What became of a comparison of two programs.
pub struct Same {
    /// outputs that differ on tiny databases, or that only one program has
    pub other: Vec<String>,
    /// written in another way, and the same for every database that keeps the promises
    pub proven: Vec<String>,
    /// written in another way, and no tiny database shows a difference: tried, not proven, and why not
    pub open: Vec<(String, String)>,
    /// written in another way, and tiny databases cannot show what that does: the output, and why
    pub blind: Vec<(String, String)>,
    /// the smallest rows for the first of those that differ
    pub card: Option<Card>,
    /// what the old program stopped and the new one does not
    pub passes: Passes,
    /// columns that hold another type or unit than before
    pub types: Vec<String>,
    /// columns that only one of the programs has
    pub shape: Vec<String>,
}

/// Columns of the outputs that both programs have, with another type or another unit than before.
fn types(old: &Program, new: &Program) -> Vec<String> {
    let of = |p: &Program| Checker::of_parts(kept(p.clone())).describe().into_iter().filter(|r| p.outputs.iter().any(|o| o.name == r[0])).map(|[o, c, t, _]| ((o, c), t.trim().to_string())).collect::<BTreeMap<_, _>>();
    let (was, is) = (of(old), of(new));
    is.iter().filter_map(|((o, c), t)| was.get(&(o.clone(), c.clone())).filter(|w| *w != t).map(|w| format!("{o}.{c} is {t} and was {w}"))).collect()
}

/// Columns of an output of both that only one of them has.
fn shape<'a>(a: &mut Gen<'a>, b: &mut Gen<'a>, ch: &card::Changed<'a>) -> crate::fault::Result<Vec<String>> {
    let mut out = vec![];
    for c in &ch.changed {
        let all = |g: &mut Gen<'a>, o: &'a Output| g.question(&o.question, None).map(|q| q.dims.into_iter().chain(q.numbers).collect::<Vec<_>>());
        let (was, is) = (all(a, c.old)?, all(b, c.new)?);
        let only = |x: &[String], y: &[String]| x.iter().filter(|n| !y.contains(n)).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        let (gone, new) = (only(&was, &is), only(&is, &was));
        if !gone.is_empty() {
            out.push(format!("{} has no {gone} any more", c.name));
        }
        if !new.is_empty() {
            out.push(format!("{} has {new}, which was not there", c.name));
        }
        if gone.is_empty() && new.is_empty() && was != is {
            out.push(format!("{} has the same ones in another order", c.name));
        }
    }
    Ok(out)
}

pub fn same<'a>(old: &'a Program, new: &'a Program, d: Db) -> Result<Same, String> {
    let mut s = moved(old, new, d)?;
    s.passes = held::passes(&mut Gen::new(old, d), &mut Gen::new(new, d), &Engine::small(d, new))?;
    s.passes.facts.extend(agreed(old, new).iter().map(|e| format!("agreed before, and not here any more: {e}")));
    Ok(s)
}

/// An example that somebody agreed to does not go away in silence.
fn agreed(old: &Program, new: &Program) -> Vec<String> {
    old.examples.iter().map(precedent::text).filter(|t| !new.examples.iter().any(|n| precedent::text(n) == *t)).collect()
}

/// Which outputs show other numbers, and how sure that is.
pub fn moved<'a>(old: &'a Program, new: &'a Program, d: Db) -> Result<Same, String> {
    let (mut a, mut b) = (Gen::new(old, d), Gen::new(new, d));
    let mut ch = card::changed(&mut a, &mut b).map_err(|f| f.title)?;
    let mut other: BTreeSet<String> = ch.gone.iter().cloned().chain(ch.fresh.iter().map(|o| o.name.clone())).collect();
    let (mut proven, mut open, mut first) = (vec![], vec![], None);
    let proofs = proofs(&a, &b, &ch);
    for c in ch.seen() {
        let card = card::cards(&mut a, &mut b, std::slice::from_ref(c), &Engine::small(d, new), 20_000, 0)?.pop();
        match (card, &proofs[&c.name]) {
            // two ways to look at one thing: one of them is wrong, and that is a mistake of this compiler
            (Some(card), Proof::Proven) => return Err(format!("{} is proven to be the same, and the engine shows a difference: a mistake of this compiler, please report it\n{}", c.name, card.text("    ", 1, false))),
            (Some(card), _) => {
                other.insert(c.name.clone());
                first = first.or(Some(card));
            }
            (None, Proof::Proven) => proven.push(c.name.clone()),
            (None, Proof::Open(why)) => open.push((c.name.clone(), why.clone())),
        }
    }
    ch.blind.retain(|(o, _)| {
        let sure = matches!(proofs.get(o), Some(Proof::Proven));
        if sure {
            proven.push(o.clone());
        }
        !sure
    });
    let shape = shape(&mut a, &mut b, &ch).map_err(|f| f.title)?;
    Ok(Same { other: other.into_iter().collect(), proven, open, blind: ch.blind, card: first, passes: Passes::default(), types: types(old, new), shape })
}

/// What a solver says about each output that is written in another way than before.
fn proofs<'a>(a: &Gen<'a>, b: &Gen<'a>, ch: &card::Changed<'a>) -> BTreeMap<String, Proof> {
    let mut p = Prover::new(vec![a, b]);
    ch.changed.iter().map(|c| (c.name.clone(), p.as_mut().map_or(Proof::Open("there is no solver here: install z3, or say where it is with Z3=/path/to/z3".into()), |p| p.same(c.old, c.new)))).collect()
}

/// `thousands of`, or fewer where every one of them has to run a text of SQL.
pub fn how_many(programs: &[&Program]) -> &'static str {
    if programs.iter().any(|p| p.entities.iter().any(|e| matches!(e.from, From::Sql { .. }))) { "300" } else { "thousands of" }
}

/// What a refresh insists on. It moves no number, so nothing else would tell that a guard is gone.
fn promises(said: &[Change]) -> Vec<String> {
    let about = |s: &Sentence| s.owner.starts_with("source ") || s.text.starts_with("require ") || s.name.starts_with("-> ") || s.name == "(is)" || s.name.ends_with(" (closes)");
    let other = |s: &Change| s.2.as_ref().is_none_or(|b| b.text != s.1.text);
    said.iter().filter(|s| about(&s.1) && other(s)).map(|(c, s, before)| format!("{}: {c} {} {}", s.owner, s.text, before.as_ref().map_or("", |b| &b.text))).collect()
}

/// The rows on which this reading gives other numbers, and how far the real numbers would be from it.
fn try_out(new: &Side, no: usize, r: &Side, d: Db, db: Option<&str>) -> Result<Outcome, String> {
    if let Some(f) = crate::check::Checker::new(&r.done).all().first() {
        return Ok(Outcome::Dropped(format!("is refused: {}", f.title)));
    }
    let (mut a, mut b) = (Gen::new(&new.done, d), Gen::new(&r.done, d));
    let ch = card::changed(&mut a, &mut b).map_err(|f| f.title)?;
    let card = if ch.seen().is_empty() { None } else { card::cards(&mut a, &mut b, ch.seen(), &Engine::small(d, &new.done), 20_000, 0)?.pop() };
    if let (None, Some((_, why))) = (&card, ch.blind.first()) {
        return Ok(Outcome::Dropped(format!("cannot be tried: {why}")));
    }
    let Some(card) = card else { return Ok(Outcome::Dropped(format!("gives the same numbers in {} tiny databases, so it is no other reading", how_many(&[&new.done, &r.done])))) };
    let moves = match db {
        Some(db) => card::movement(&mut a, &mut b, &ch.changed, &Engine::on(d, db, true, &new.done))?,
        None => vec![],
    };
    let said = changes(&sentences(&new.raw, &new.files), &sentences(&r.raw, &r.files));
    let title = said.iter().find(|s| s.0 != '-').or(said.first()).map(|s| format!("{}{}", if s.0 == '-' { "without " } else { "" }, s.1.text)).unwrap_or_default();
    Ok(Outcome::Open(Box::new(Other { no, words: r.words(), said: show(&said), title, card, moves })))
}

/// The same work for each, `n` at a time.
fn side_by_side<T: Sync, R: Send>(all: &[T], n: usize, f: &(dyn Fn(usize, &T) -> Result<R, String> + Sync)) -> Vec<Result<R, String>> {
    let all: Vec<(usize, &T)> = all.iter().enumerate().collect();
    all.chunks(n).flat_map(|some| std::thread::scope(|s| some.iter().map(|(i, x)| s.spawn(move || f(*i, x))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap_or(Err("died".into()))).collect::<Vec<_>>())).collect()
}

impl Side {
    /// `words.txt` beside the program: one sentence in the words of the business.
    fn words(&self) -> Option<String> {
        let (path, _) = self.files.0.last()?;
        let text = std::fs::read_to_string(std::path::Path::new(path).with_file_name("words.txt")).ok()?;
        Some(text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty())
    }
}

pub fn review(old: &Side, new: &Side, others: &[Side], d: Db, flags: &[String]) -> Result<(), String> {
    let flag = |n: &str| flags.iter().find_map(|f| f.strip_prefix(n));
    let db = flag("--db=");
    let small = Engine::small(d, &new.done);
    let (mut a, mut b) = (Gen::new(&old.done, d), Gen::new(&new.done, d));
    let ch = card::changed(&mut a, &mut b).map_err(|f| new.files.show(&f))?;
    let said = changes(&sentences(&old.raw, &old.files), &sentences(&new.raw, &new.files));
    let old_reasons = stale(&said);
    if !old_reasons.is_empty() {
        println!("Does the reason still fit? The rule is another one now, and its reason was left as it was\n{}", old_reasons.iter().map(|s| format!("  {}\n    {}\n        {}\n", s.owner, s.text, s.why)).collect::<String>());
    }
    println!("What is said now\n{}", show(&said));
    let before: Vec<String> = crate::contract::trust(&old.done).into_iter().map(|t| t.words).collect();
    let trusted: Vec<String> = crate::contract::trust(&new.done).into_iter().filter(|t| !before.contains(&t.words)).map(|t| t.words).collect();
    if !trusted.is_empty() {
        println!("Taken on trust from now on: no row could show that it is wrong\n    {}\n", trusted.join("\n    "));
    }

    let cards = if ch.seen().is_empty() { vec![] } else { card::cards(&mut a, &mut b, ch.seen(), &small, 20_000, 3)? };
    if !ch.blind.is_empty() {
        println!("What no tiny database can show\n    {}\n", ch.blind.iter().map(|(o, why)| format!("{o}: {why}")).collect::<Vec<_>>().join("\n    "));
    }
    if cards.is_empty() && !ch.seen().is_empty() {
        println!("What that does\n    nothing that {} tiny databases could show, for {}: tried, not proven\n", how_many(&[&old.done, &new.done]), ch.seen().iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", "));
    }
    if !cards.is_empty() {
        println!("What that does, on the smallest rows");
        for c in &cards {
            println!("{}    it takes {}\n", c.text("    ", 6, false), c.takes());
        }
    }
    let promises = promises(&said);
    let passes = held::passes(&mut a, &mut b, &small)?;
    if passes.weaker() {
        println!("What stopped before goes through now\n{}", passes.text("    "));
    }
    if !passes.open.is_empty() {
        println!("Said in another way; nothing that it stopped got through in thousands of tiny databases, tried and not proven\n    {}\n", passes.open.iter().map(|(w, why)| format!("{w}: {why}")).collect::<Vec<_>>().join("\n    "));
    }
    let mut worked = vec![];
    for o in &ch.fresh {
        if let Some(why) = crate::world::untried(&new.done, &o.question) {
            println!("{} cannot be shown on a few rows: {why}\n", o.name);
        } else if let Some(c) = card::worked(&mut b, o, &small)? {
            println!("{} on a few rows\n{}", o.name, c.text("    ", 1, false).replace("no row → ", ""));
            worked.push(c);
        }
    }
    // `clickhouse local` lets one process at a time into a folder
    let at_once = if db.is_none() { 4 } else { d.about().readers };
    let mut open = vec![];
    let mut dropped = vec![];
    for (i, o) in side_by_side(others, at_once, &|i, r| try_out(new, i + 1, r, d, db)).into_iter().enumerate() {
        match o? {
            Outcome::Open(o) => open.push(*o),
            Outcome::Dropped(why) => dropped.push(format!("reading {} {why}", i + 1)),
        }
    }
    if !open.is_empty() {
        println!("The request could also mean. Is one of these what you meant?");
        for o in &open {
            println!("  {}. {}\n     instead of what is said now:\n{}", o.no, o.words.as_ref().map_or("(no words)".into(), |w| format!("\"{w}\"")), o.said.lines().map(|l| format!("     {l}\n")).collect::<String>().trim_end());
            println!("     then the numbers would be others, for example:");
            print!("{}", o.card.text("       ", 1, true).replace(" → no row", " → would not be there").replace("no row → ", "would also be there: "));
            // of the output just shown, unless only others move
            let largest = o.moves.iter().max_by(|x, y| x.weight().partial_cmp(&y.weight()).unwrap_or(std::cmp::Ordering::Equal));
            let same = o.moves.iter().find(|m| m.moved > 0 && o.card.outputs.first().is_some_and(|c| c.name == m.name));
            if let Some(m) = same.or(largest) {
                println!("       on your data: {}", if m.moved == 0 { "no difference today".into() } else { format!("{}{}", if same.is_none() { format!("{}, ", m.name) } else { String::new() }, m.text()) });
            }
            println!();
        }
    }
    dropped.iter().for_each(|d| println!("  {d}\n"));
    let agreed = agreed(&old.done, &new.done);
    if !agreed.is_empty() {
        println!("Agreed before, and not here any more\n    {}\n", agreed.join("\n    "));
    }
    let broken = precedent::broken(&mut b, &small)?;
    if !broken.is_empty() {
        println!("Against what was agreed before\n    {}\n", broken.join("\n    "));
    }
    if let Some(db) = db {
        let real = Engine::on(d, db, true, &new.done);
        println!("Your numbers");
        let moves = card::movement(&mut a, &mut b, &ch.changed, &real)?;
        for m in &moves {
            println!("    {:<24} {}", m.name, m.text());
        }
        // a month that is over has been reported
        let now = match &new.done.clock {
            Some((t, c)) => real.run(&format!("SELECT {} AS now FROM {t};", d.maybe_text(&format!("max({})", crate::sql::q(c)))))?.first().and_then(|r| r["now"].as_str().map(str::to_string)),
            None => Some(new.done.now.clone()),
        };
        let month = format!("{}-01", now.as_ref().and_then(|n| n.get(..7)).unwrap_or("0000-00"));
        let over: Vec<&Move> = moves.iter().filter(|m| m.span.as_ref().is_some_and(|s| s.0 < month)).collect();
        // a day is a day of one place for ever: that cannot be dated
        let how = if old.done.zone == new.done.zone { format!(". To keep what was reported: `since {month} ...`") } else { String::new() };
        if let Some(first) = over.iter().filter_map(|m| m.span.as_ref().map(|s| &s.0)).min() {
            println!("    numbers of months that are over change too, from {first} on ({}){how}", over.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(", "));
        }
        for o in &ch.fresh {
            let (n, rows) = card::look(&mut b, o, &real)?;
            println!("    {:<24} new, {n} rows; the last ones:\n        {}", o.name, rows.join("\n        "));
        }
    }
    let types = types(&old.done, &new.done);
    if !types.is_empty() {
        println!("    another type: {}", types.join("; "));
    }
    let shape = shape(&mut a, &mut b, &ch).map_err(|f| f.title)?;
    if !shape.is_empty() {
        println!("    other columns: {}", shape.join("; "));
    }
    if !ch.gone.is_empty() {
        println!("    gone: {}", ch.gone.join(", "));
    }
    if !ch.same.is_empty() {
        println!("    the same as before: {}", ch.same.join(", "));
    }
    // the same consequences for the same outputs give the same seal, whatever else was merged meanwhile
    let mut all: Vec<String> = ch.changed.iter().map(|c| c.meaning.clone()).collect();
    for o in &ch.fresh {
        all.push(format!("{}: new -> {}", o.name, b.print(o).map_err(|f| f.title)?));
    }
    all.extend(ch.gone.iter().map(|g| format!("{g}: gone")));
    all.extend(promises);
    all.extend(agreed.iter().map(|e| format!("no longer agreed: {e}")));
    all.sort();
    let seal = fingerprint(&all.join("\n"));
    println!("\nseal {}", &seal[..8]);
    if let Some(title) = flag("--approve=") {
        for (i, c) in cards.iter().enumerate() {
            println!("\n{}", precedent::write(&if i == 0 { title.to_string() } else { format!("{title} ({})", i + 1) }, c, true, d));
        }
        for c in &worked {
            println!("\n{}", precedent::write(&format!("{title}: {}", c.outputs[0].name), c, true, d));
        }
        // the answer "no, as written" is kept too
        for o in &open {
            println!("{}", precedent::write(&format!("{title}: not {}", o.words.clone().unwrap_or(o.title.clone()).replace(['`', '\''], "")), &o.card, false, d));
        }
    }
    if let Some(want) = flag("--seal=").filter(|w| *w != &seal[..8]) {
        return Err(format!("the approval {want} was given for other consequences"));
    }
    Ok(())
}
