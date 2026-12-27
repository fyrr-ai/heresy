//! What a person approves: the smallest rows on which two programs differ, what makes the difference, and how the real
//! numbers move.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::ast::*;
use crate::check::{Checker, Sum, Ty, kept};
use crate::engine::Engine;
use crate::db::Db;
use crate::sql::{Asked, Gen, q, said};
use crate::world::{Guard, Table, guards, clock, enough, escapes, given, output_touches, random, refused, sources_of, tables, world_name};

type Row = BTreeMap<String, String>;

/// Always the same worlds, so that a card never changes by itself. The tests try others.
fn seed() -> u64 {
    std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1)
}

/// One output on the example: the rows before and after.
pub struct Seen {
    pub name: String,
    pub dims: Vec<String>,
    pub numbers: Vec<String>,
    pub old: Vec<Value>,
    pub new: Vec<Value>,
}

pub struct Card {
    pub outputs: Vec<Seen>,
    /// table, row: the columns that take part
    pub rows: Vec<(String, Row)>,
    /// cells that decide: number of the row, column, its value, the values without a difference
    pub matters: Vec<(usize, String, String, Vec<String>)>,
    /// columns that only find another row
    ids: BTreeSet<String>,
    /// columns as the sources list them
    order: Vec<String>,
    /// columns that only one of the two programs looks at
    apart: BTreeSet<(String, String)>,
    /// share of the random worlds that show a difference
    pub share: f64,
}

fn same_columns(a: &Asked, b: &Asked) -> (Vec<String>, Vec<String>) {
    let new: Vec<&String> = b.dims.iter().chain(&b.numbers).collect();
    let keep = |v: &[String]| v.iter().filter(|c| new.contains(c)).cloned().collect();
    (keep(&a.dims), keep(&a.numbers))
}

/// One number for what the cells of a row say, however they are stored: 200.00, 200.0000 and the float 200 are one number. The texts `01` and `1` are two.
fn said_in(cols: &[String], d: Db) -> String {
    d.hash(&cols.iter().map(|c| d.by_value(&q(c))).collect::<Vec<_>>())
}

/// `SELECT w` of the worlds in which two relations hold different rows.
fn differ(one: &str, two: &str, cols: &[String], d: Db) -> String {
    let hash = said_in(cols, d);
    format!("SELECT DISTINCT w__ FROM (SELECT w__, h__ FROM (SELECT w__, {hash} AS h__, 1 AS s__ FROM {one} UNION ALL SELECT w__, {hash} AS h__, -1 AS s__ FROM {two}) AS b GROUP BY w__, h__ HAVING sum(s__) <> 0) AS d")
}

/// The same worlds with `weak__`: how many of the rows that differ hold no number or a zero, which tell a reader little.
fn differ_well(one: &str, two: &str, cols: &[String], number: Option<&String>, d: Db) -> String {
    let hash = said_in(cols, d);
    let weak = number.map(|n| q(n)).map_or("0".to_string(), |n| format!("CASE WHEN {n} IS NULL OR {} = '0' THEN 1 ELSE 0 END", d.maybe_text(&n)));
    let side = |t: &str, s: i32| format!("SELECT w__, {hash} AS h__, {weak} AS weak__, {s} AS s__ FROM {t}");
    format!("SELECT w__, sum(most__) AS weak__ FROM (SELECT w__, h__, max(weak__) AS most__ FROM ({} UNION ALL {}) AS b GROUP BY w__, h__ HAVING sum(s__) <> 0) AS d GROUP BY w__", side(one, 1), side(two, -1))
}

/// What reading a world costs: its rows, unusual values, and a second version of the same thing.
fn costs(all: &[Table], d: Db) -> String {
    let each: Vec<String> = all
        .iter()
        .map(|t| {
            let again = if t.key.is_empty() { "0".into() } else { format!("CASE WHEN row_number() OVER (PARTITION BY w__, {} ORDER BY r__) > 1 THEN 40 ELSE 0 END", t.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ")) };
            format!("SELECT w__, cost__ + {again} AS price FROM {}", world_name(&t.name))
        })
        .collect();
    format!("{} SELECT w__, sum(price) AS cost, count(*) AS n FROM ({}) AS c GROUP BY w__;\n", d.temp("costs"), each.join(" UNION ALL "))
}

pub struct Change<'a> {
    pub name: String,
    pub old: &'a Output,
    pub new: &'a Output,
    pub dims: Vec<String>,
    pub numbers: Vec<String>,
    /// what both mean, to recognise the same change later
    pub meaning: String,
}

impl<'a> Changed<'a> {
    /// The changes that tiny databases can show.
    pub fn seen(&self) -> &[Change<'a>] {
        &self.changed[..self.changed.iter().take_while(|c| !self.blind.iter().any(|b| b.0 == c.name)).count()]
    }
}

impl Change<'_> {
    fn cols(&self) -> Vec<String> {
        self.dims.iter().chain(&self.numbers).cloned().collect()
    }
    /// How much a person learns from seeing this move: a number says more than the count of what it still waits for.
    fn says(&self, view: &[String]) -> i64 {
        if self.numbers.iter().any(|n| view.contains(n) && !self.gap(n)) { 5 } else { 1 }
    }
    fn gap(&self, col: &String) -> bool {
        self.new.question.items.iter().any(|i| i.name.as_ref() == Some(col) && matches!(&i.expr.e, E::Call(k) if k.name == "waiting"))
    }
    /// What can be seen to move: each number for itself, with its group.
    fn views(&self) -> Vec<Vec<String>> {
        if self.numbers.is_empty() || self.new.question.each.is_some() {
            return vec![self.cols()];
        }
        self.numbers.iter().map(|n| self.dims.iter().chain([n]).cloned().collect()).collect()
    }
}

pub struct Changed<'a> {
    pub changed: Vec<Change<'a>>,
    pub same: Vec<String>,
    pub fresh: Vec<&'a Output>,
    pub gone: Vec<String>,
    /// other than before, and nothing that a tiny database can show: the output, and why
    pub blind: Vec<(String, String)>,
}

/// Outputs of both programs whose meaning is not the same.
pub fn changed<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>) -> crate::fault::Result<Changed<'a>> {
    let mut out = Changed { changed: vec![], same: vec![], fresh: vec![], gone: vec![], blind: vec![] };
    for n in &new.p.outputs {
        let Some(o) = old.p.outputs.iter().find(|o| o.name == n.name) else {
            out.fresh.push(n);
            continue;
        };
        let (a, b) = (old.print(o)?, new.print(n)?);
        if a == b {
            out.same.push(n.name.clone());
            continue;
        }
        let engine = new.d.about().word;
        let session = (old.p.session(engine) != new.p.session(engine)).then(|| "the `session` is another one, and it can change what everything says".to_string());
        if let Some(why) = session.or_else(|| crate::world::untried(old.p, &o.question)).or_else(|| crate::world::untried(new.p, &n.question)) {
            out.blind.push((n.name.clone(), why));
        }
        let (dims, numbers) = same_columns(&old.question(&o.question, None)?, &new.question(&n.question, None)?);
        out.changed.push(Change { name: n.name.clone(), old: o, new: n, dims, numbers, meaning: format!("{}: {a} -> {b}", n.name) });
    }
    out.gone = old.p.outputs.iter().filter(|o| !new.p.outputs.iter().any(|n| n.name == o.name)).map(|o| o.name.clone()).collect();
    // those that can be tried come first
    out.changed.sort_by_key(|c| out.blind.iter().any(|b| b.0 == c.name));
    Ok(out)
}

/// Both programs over prepared worlds: `o0, n0, o1, n1 ...`.
fn both<'a>(old: &Gen<'a>, new: &Gen<'a>, changes: &[Change<'a>]) -> Result<String, String> {
    let mut s = String::new();
    for (i, c) in changes.iter().enumerate() {
        for (g, o, name) in [(old, c.old, "o"), (new, c.new, "n")] {
            s += &format!("{}\n{};\n", g.d.temp(&format!("{name}{i}")), g.question(&o.question, None).map_err(|f| f.title)?.sql);
        }
    }
    Ok(s)
}

/// What one of these programs refuses is no example.
fn bad(programs: &[&Gen], all: &[Table]) -> String {
    // what the last one accepts is what counts from now on
    let ruled_out = programs.last().map(|g| crate::world::ruled_out(g, all)).unwrap_or_default();
    let bad: Vec<String> = programs.iter().flat_map(|g| refused(g, all)).map(|r| r.1).chain(ruled_out).collect();
    let bad = if bad.is_empty() { format!("SELECT w__ FROM {} WHERE w__ < 0", world_name(&all[0].name)) } else { bad.join("\nUNION ALL ") };
    format!("{} SELECT DISTINCT w__ FROM ({bad}) AS b;\n", programs[0].d.temp("bad"))
}

/// Tiny worlds for these outputs: the sources, with the values worth trying.
#[allow(clippy::type_complexity)]
fn stage(programs: [(&Program, Vec<&Output>); 2], d: Db) -> (Vec<Table>, BTreeSet<(String, String)>, BTreeSet<(String, String)>) {
    let mut touched = BTreeSet::new();
    let mut by: Vec<BTreeSet<(String, String)>> = vec![];
    let mut used = BTreeSet::new();
    for (p, outputs) in &programs {
        let all: BTreeSet<(String, String)> = outputs.iter().flat_map(|o| output_touches(p, o)).collect();
        used.extend(sources_of(p, &all));
        touched.extend(all.iter().cloned());
        by.push(all);
    }
    let apart = by[0].symmetric_difference(&by[1]).cloned().collect();
    let mut all = tables(&[programs[0].0, programs[1].0], &used, false, d);
    still(&mut all, &touched);
    (all, touched, apart)
}

/// Columns that no definition reads stay at their simplest value.
fn still(all: &mut [Table], touched: &BTreeSet<(String, String)>) {
    for t in all {
        for c in &mut t.cells {
            if !touched.contains(&(t.name.clone(), c.name.clone())) && !t.key.contains(&c.name) {
                c.values.truncate(1);
                c.few = 1;
                c.one = c.values.clone();
            }
        }
    }
}

/// Rows that came back, as constants again.
fn rows_of<'v>(all: &[Table], found: impl Iterator<Item = &'v Value>) -> Vec<(String, Row)> {
    found
        .map(|r| {
            let t = &all[r["source__"].as_u64().unwrap_or(0) as usize];
            (t.name.clone(), t.cells.iter().map(|c| (c.name.clone(), c.constant(&r[&c.name]))).collect())
        })
        .collect()
}

/// The worlds in which the same numbers move, by the one that is cheapest to read.
struct Sig {
    /// one bit per number that moves
    bits: u64,
    world: u64,
    cost: u64,
    seen: u64,
    rows: u64,
}

/// The smallest examples that together show every number that moves, at most `most` of them. `most` 0: only the very
/// smallest example, whatever it shows.
pub fn cards<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>, changes: &[Change<'a>], engine: &Engine, worlds: usize, most: usize) -> Result<Vec<Card>, String> {
    // a change of a core definition can reach hundreds of outputs: the first ones tell the story
    let changes = &changes[..changes.len().min(40)];
    if changes.is_empty() {
        return Ok(vec![]);
    }
    let d = engine.d;
    (old.world, new.world) = (true, true);
    let (all, touched, apart) = stage([(old.p, changes.iter().map(|c| c.old).collect()), (new.p, changes.iter().map(|c| c.new).collect())], d);
    let worlds = enough(&[old.p, new.p], &all, worlds, d);
    let mut script = random(&all, worlds, seed(), d) + &clock(&[old.p, new.p], &all, d) + &escapes(&[old.p, new.p], &all, worlds, d) + &both(old, new, changes)? + &bad(&[old, new], &all);
    script += &costs(&all, d);
    let mut views: Vec<(usize, Vec<String>)> = changes.iter().enumerate().flat_map(|(i, c)| c.views().into_iter().map(move |v| (i, v))).collect();
    if views.len() > 60 {
        views = changes.iter().enumerate().map(|(i, c)| (i, c.cols())).collect();
    }
    let int = d.type_name(Ty::Int);
    let seen: Vec<String> = views
        .iter()
        .enumerate()
        .map(|(b, (i, cols))| {
            let number = cols.last().filter(|n| cols.len() == changes[*i].dims.len() + 1 && !changes[*i].gap(n));
            format!("SELECT w__, CAST({} AS {int}) AS bit, weak__ AS weak FROM ({}) AS d", 1u64 << b, differ_well(&format!("o{i}"), &format!("n{i}"), cols, number, d))
        })
        .collect();
    // for every set of outputs that differ together: the world that is cheapest to read
    script += &format!(
        "{} SELECT sig, {} AS w__, min(price) AS cost, {} AS n, count(*) AS seen FROM (SELECT g.x AS x, g.sig AS sig, c.cost + 30 * g.weak AS price, c.n AS n FROM (SELECT w__ AS x, sum(bit) AS sig, sum(weak) AS weak FROM ({}) AS s GROUP BY w__) AS g JOIN costs AS c ON c.w__ = g.x WHERE g.x NOT IN (SELECT w__ FROM bad)) AS h GROUP BY sig;\n",
        d.temp("sigs"),
        d.cheapest("x", "price"),
        d.cheapest("n", "price"),
        seen.join("\nUNION ALL ")
    );
    script += "SELECT 'sig' AS kind__, sig, w__, cost, seen, n FROM sigs ORDER BY cost, w__;\n";
    for (i, t) in all.iter().enumerate() {
        let cols: Vec<String> = t.cells.iter().map(|c| c.read(d)).collect();
        script += &format!("SELECT 'row' AS kind__, {i} AS source__, w__, {} FROM {} WHERE w__ IN (SELECT w__ FROM sigs) ORDER BY w__, r__;\n", cols.join(", "), world_name(&t.name));
    }
    let found = engine.run(&script)?;
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).or_else(|| v.as_f64().map(|f| f as u64)).unwrap_or(0);
    let sigs: Vec<Sig> = found.iter().filter(|r| r["kind__"] == "sig").map(|r| Sig { bits: number(&r["sig"]), world: number(&r["w__"]), cost: number(&r["cost"]), seen: number(&r["seen"]), rows: number(&r["n"]) }).collect();
    let ids: BTreeSet<String> = [old.p, new.p].iter().flat_map(|p| p.entities.iter().flat_map(|e| e.key.iter().cloned())).collect();
    let mut cards = vec![];
    let mut covered = 0u64;
    while cards.len() < most.max(1) {
        // much to see on few rows: one more row must show at least one more number that moves
        let worth = |s: &&Sig| {
            let seen: i64 = views.iter().enumerate().filter(|(b, _)| s.bits & !covered & (1 << b) != 0).map(|(_, (i, cols))| changes[*i].says(cols)).sum();
            if most == 0 { 0 } else { seen - 2 * s.rows as i64 }
        };
        // after the first example only another output is news, or much on few rows
        let names = |bits: u64| views.iter().enumerate().filter(|(b, _)| bits & (1 << b) != 0).map(|(_, v)| v.0).collect::<BTreeSet<usize>>();
        let news = |s: &&Sig| s.bits & !covered != 0 && (cards.is_empty() || !names(s.bits).is_subset(&names(covered)) || worth(s) > 0);
        let Some(best) = sigs.iter().filter(news).max_by_key(|s| (worth(s), std::cmp::Reverse((s.cost, s.world)))) else { break };
        let mut lead: Vec<(usize, Vec<String>)> = views.iter().enumerate().filter(|(b, _)| best.bits & !covered & (1 << b) != 0).map(|(_, v)| v.clone()).collect();
        if most == 0 {
            lead.truncate(1);
        }
        covered |= best.bits;
        let rows = rows_of(&all, found.iter().filter(|r| r["kind__"] == "row" && number(&r["w__"]) == best.world));
        let (stage, goal) = (Stage { old, new, engine, all: &all }, Goal::Differ { changes, lead: &lead });
        let rows = stage.simplify(&goal, stage.shrink(&goal, rows)?)?;
        let mut card = explain(old, new, changes, &lead, engine, &all, &rows, &touched)?;
        card.share = sigs.iter().map(|s| s.seen).sum::<u64>() as f64 / worlds as f64;
        card.ids = ids.clone();
        card.order = all.iter().flat_map(|t| t.cells.iter().map(|c| c.name.clone())).collect();
        card.apart = apart.clone();
        cards.push(card);
    }
    Ok(cards)
}

/// A value that came back as JSON, as a constant again.
pub fn literal(v: &Value, like: &str, clock: bool) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::String(s) if clock || like.starts_with("TIMESTAMP") => format!("TIMESTAMP '{}'", &s[..19.min(s.len())]),
        Value::String(s) if like.starts_with("DATE") => format!("DATE '{}'", &s[..10]),
        Value::String(s) if like.starts_with('\'') || like == "NULL" => format!("'{}'", s.replace('\'', "''")),
        // `100.00` is the 100 of the list
        Value::String(s) if s.contains('.') && s.parse::<f64>().is_ok() => s.trim_end_matches('0').trim_end_matches('.').to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            let s = n.to_string();
            s.strip_suffix(".0").map_or(s.clone(), str::to_string)
        }
        other => other.to_string(),
    }
}

/// Two programs on tiny databases.
struct Stage<'x, 'a> {
    old: &'x Gen<'a>,
    new: &'x Gen<'a>,
    engine: &'x Engine,
    all: &'x [Table],
}

/// What the smallest rows have to show.
enum Goal<'x, 'a> {
    /// all these outputs differ
    Differ { changes: &'x [Change<'a>], lead: &'x [(usize, Vec<String>)] },
    /// the old program stops in these worlds, and the new one goes on
    Passes { stops: &'x str },
}

impl<'x, 'a> Stage<'x, 'a> {
    /// Which of these tiny databases show everything that the goal asks for?
    fn showing(&self, goal: &Goal<'x, 'a>, tries: &[Vec<(String, Row)>]) -> Result<BTreeSet<usize>, String> {
        let (d, all) = (self.engine.d, self.all);
        let mut data: BTreeMap<String, Vec<(usize, Row)>> = BTreeMap::new();
        for (w, rows) in tries.iter().enumerate() {
            rows.iter().for_each(|(t, r)| data.entry(t.clone()).or_default().push((w, r.clone())));
        }
        let mut script = given(all, &data, d) + &clock(&[self.old.p, self.new.p], all, d) + &escapes(&[self.old.p, self.new.p], all, tries.len(), d);
        let wanted = match goal {
            Goal::Differ { changes, lead } => {
                script += &(both(self.old, self.new, changes)? + &bad(&[self.old, self.new], all));
                for (i, cols) in *lead {
                    script += &format!("SELECT {i} AS lead__, w__ FROM ({}) AS d WHERE w__ NOT IN (SELECT w__ FROM bad);\n", differ(&format!("o{i}"), &format!("n{i}"), cols, d));
                }
                lead.len()
            }
            Goal::Passes { stops } => {
                script += &(bad(&[self.new], all) + &format!("SELECT DISTINCT w__ FROM ({stops}) AS d WHERE w__ NOT IN (SELECT w__ FROM bad);\n"));
                1
            }
        };
        let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
        for r in self.engine.run(&script)? {
            *seen.entry(r["w__"].as_u64().unwrap_or(0) as usize).or_default() += 1;
        }
        // a source with one row per key never holds two
        let twice = |rows: &[(String, Row)]| {
            let mut keys = BTreeSet::new();
            rows.iter().any(|(t, r)| all.iter().any(|a| a.name == *t && a.unique && !keys.insert((t.clone(), a.key.iter().map(|k| r.get(k).cloned()).collect::<Vec<_>>()))))
        };
        Ok(seen.into_iter().filter(|(w, n)| *n == wanted && !twice(&tries[*w])).map(|(w, _)| w).collect())
    }

    /// The fewest of these rows that still show it.
    fn shrink(&self, goal: &Goal<'x, 'a>, mut rows: Vec<(String, Row)>) -> Result<Vec<(String, Row)>, String> {
        let some = |rows: &[(String, Row)], keep: &dyn Fn(usize) -> bool| rows.iter().enumerate().filter(|(n, _)| keep(*n)).map(|(_, r)| r.clone()).collect::<Vec<_>>();
        // too many to try every choice of them: take away what can go one by one, as many at once as possible
        while rows.len() > 9 {
            let one: Vec<usize> = self.showing(goal, &(0..rows.len()).map(|n| some(&rows, &|m| m != n)).collect::<Vec<_>>())?.into_iter().collect();
            let tries: Vec<_> = (1..=one.len()).map(|k| some(&rows, &|m| !one[..k].contains(&m))).collect();
            if one.is_empty() {
                break;
            }
            let Some(most) = self.showing(goal, &tries)?.into_iter().max() else { break };
            rows = tries[most].clone();
        }
        if rows.len() < 2 || rows.len() > 9 {
            return Ok(rows);
        }
        let tries: Vec<_> = (0..1usize << rows.len()).map(|w| some(&rows, &|m| w & (1 << m) != 0)).collect();
        let best = self.showing(goal, &tries)?.into_iter().filter(|w| *w > 0).min_by_key(|w| (w.count_ones(), *w));
        Ok(best.map_or(rows, |w| tries[w].clone()))
    }

    /// The simplest values that still show it: the first ones of each list.
    fn simplify(&self, goal: &Goal<'x, 'a>, mut rows: Vec<(String, Row)>) -> Result<Vec<(String, Row)>, String> {
        for _ in 0..3 {
            // one cell at a time
            let mut edits: Vec<(usize, String, String)> = vec![];
            for (n, (table, row)) in rows.iter().enumerate() {
                let t = self.all.iter().find(|t| t.name == *table).expect("known");
                for c in t.cells.iter().filter(|c| !c.clock) {
                    let at = c.values.iter().position(|v| Some(v) == row.get(&c.name)).unwrap_or(0);
                    edits.extend(c.values[..at].iter().map(|v| (n, c.name.clone(), v.clone())));
                }
            }
            let with = |some: &[(usize, String, String)]| {
                let mut rows = rows.clone();
                some.iter().for_each(|(n, c, v)| {
                    rows[*n].1.insert(c.clone(), v.clone());
                });
                rows
            };
            if edits.is_empty() {
                break;
            }
            let fine = self.showing(goal, &edits.iter().map(|e| with(std::slice::from_ref(e))).collect::<Vec<_>>())?;
            let mut done = BTreeSet::new();
            let edits: Vec<_> = edits.into_iter().enumerate().filter(|(w, e)| fine.contains(w) && done.insert((e.0, e.1.clone()))).map(|(_, e)| e).collect();
            // then as many of them together as possible
            let Some(most) = self.showing(goal, &(1..=edits.len()).map(|k| with(&edits[..k])).collect::<Vec<_>>())?.into_iter().max() else { break };
            rows = with(&edits[..=most]);
            if most + 1 == edits.len() {
                break;
            }
        }
        Ok(rows)
    }
}

/// A constant as a person writes it.
fn plain(v: &str) -> String {
    let inside = |v: &str, word: &str| v.strip_prefix(word).and_then(|v| v.strip_suffix('\'')).map(str::to_string);
    if let Some(t) = inside(v, "TIMESTAMP '") {
        return t.strip_suffix(":00").map_or(t.clone(), str::to_string);
    }
    if let Some((own, _)) = v.strip_prefix("CAST(").and_then(|v| v.rsplit_once(" AS ")) {
        return own.to_string();
    }
    inside(v, "DATE '").unwrap_or_else(|| match inside(v, "'").as_deref() {
        Some("") => "an empty text".into(),
        Some(t) => t.replace("''", "'"),
        None => v.to_string(),
    })
}

fn short(v: &str) -> String {
    if v == "NULL" { "nothing".into() } else { plain(v).trim_end_matches(" 12:00").to_string() }
}

/// Change one cell at a time: where does the difference go away?
#[allow(clippy::too_many_arguments)]
fn explain<'a>(old: &Gen<'a>, new: &Gen<'a>, changes: &[Change<'a>], lead: &[(usize, Vec<String>)], engine: &Engine, all: &[Table], rows: &[(String, Row)], touched: &BTreeSet<(String, String)>) -> Result<Card, String> {
    let d = engine.d;
    // world 0 is the example itself; every other world differs from it in one cell
    let mut worlds: Vec<Option<(usize, String, String)>> = vec![None];
    for (n, (table, row)) in rows.iter().enumerate() {
        let t = all.iter().find(|t| t.name == *table).expect("known");
        for c in t.cells.iter().filter(|c| !c.clock && touched.contains(&(table.clone(), c.name.clone()))) {
            for v in c.values.iter().filter(|v| Some(*v) != row.get(&c.name)) {
                worlds.push(Some((n, c.name.clone(), v.clone())));
            }
        }
    }
    let mut data: BTreeMap<String, Vec<(usize, Row)>> = BTreeMap::new();
    for (w, change) in worlds.iter().enumerate() {
        for (n, (table, row)) in rows.iter().enumerate() {
            let mut row = row.clone();
            if let Some((m, col, v)) = change
                && *m == n
            {
                row.insert(col.clone(), v.clone());
            }
            data.entry(table.clone()).or_default().push((w, row));
        }
    }
    let mut script = given(all, &data, d) + &clock(&[old.p, new.p], all, d) + &escapes(&[old.p, new.p], all, worlds.len(), d) + &both(old, new, changes)?;
    for (n, (i, cols)) in lead.iter().enumerate() {
        script += &format!("SELECT {n} AS lead__, w__ FROM ({}) AS d ORDER BY w__;\n", differ(&format!("o{i}"), &format!("n{i}"), cols, d));
    }
    for (i, c) in changes.iter().enumerate() {
        script += &format!("SELECT {i} AS change__, w__ FROM ({}) AS d WHERE w__ = 0;\n", differ(&format!("o{i}"), &format!("n{i}"), &c.cols(), d));
        let cols = c.cols().iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        for name in ["o", "n"] {
            script += &format!("SELECT '{name}{i}' AS side__, {cols} FROM {name}{i} WHERE w__ = 0 ORDER BY {cols};\n");
        }
    }
    let found = engine.run(&script)?;
    let pairs = |k: &str| -> BTreeSet<(usize, usize)> { found.iter().filter(|r| r[k].is_number() && r["w__"].is_number()).map(|r| (r[k].as_u64().unwrap_or(0) as usize, r["w__"].as_u64().unwrap_or(0) as usize)).collect() };
    let (differs, led) = (pairs("change__"), pairs("lead__"));
    let mut outputs = vec![];
    for (i, c) in changes.iter().enumerate().filter(|(i, _)| differs.contains(&(*i, 0))) {
        let side = |s: &str| {
            found
                .iter()
                .filter(|r| r["side__"].as_str() == Some(&format!("{s}{i}")))
                .map(|r| {
                    let mut r = r.clone();
                    r.as_object_mut().expect("a row").remove("side__");
                    r
                })
                .collect::<Vec<_>>()
        };
        outputs.push(Seen { name: c.name.clone(), dims: c.dims.clone(), numbers: c.numbers.clone(), old: side("o"), new: side("n") });
    }
    let mut matters = vec![];
    for (n, (table, row)) in rows.iter().enumerate() {
        let t = all.iter().find(|t| t.name == *table).expect("known");
        for c in &t.cells {
            let tried: Vec<(usize, &String)> = worlds.iter().enumerate().filter_map(|(w, x)| x.as_ref().filter(|x| x.0 == n && x.1 == c.name).map(|x| (w, &x.2))).collect();
            if tried.is_empty() {
                continue;
            }
            // the difference is gone when no output shows it any more
            let gone: Vec<String> = tried.iter().filter(|(w, _)| !(0..lead.len()).any(|i| led.contains(&(i, *w)))).map(|(_, v)| short(v)).collect();
            if !gone.is_empty() {
                matters.push((n, c.name.clone(), short(&row[&c.name]), gone));
            }
        }
    }
    let shown = rows
        .iter()
        .map(|(t, r)| {
            let table = all.iter().find(|x| x.name == *t).expect("known");
            // two versions of one thing: then it is worth reading which one is newer
            let several = !table.key.is_empty() && rows.iter().filter(|x| x.0 == *t && table.key.iter().all(|k| x.1.get(k) == r.get(k))).count() > 1;
            (t.clone(), r.iter().filter(|(c, _)| touched.contains(&(t.clone(), (*c).clone())) || (several && table.cells.iter().any(|x| x.clock && x.name == **c))).map(|(c, v)| (c.clone(), v.clone())).collect())
        })
        .collect();
    Ok(Card { outputs, rows: shown, matters, ids: BTreeSet::new(), order: vec![], apart: BTreeSet::new(), share: 0.0 })
}

/// How one output moves on real data.
pub struct Move {
    pub name: String,
    pub moved: u64,
    /// before and now
    pub rows: (u64, u64),
    pub totals: Vec<(String, f64, f64)>,
    /// numbers that do not add up, where no total can be asked: the mean of the rows
    pub means: Vec<(String, f64, f64)>,
    /// first and last day of what moves: is a closed month among them?
    pub span: Option<(String, String)>,
}

impl Move {
    /// The largest relative step of a total.
    pub fn weight(&self) -> f64 {
        let step = self.totals.iter().chain(&self.means).map(|(_, a, b)| if *a == 0.0 { 1.0 } else { ((b - a) / a).abs() }).fold(0.0, f64::max);
        step + if self.moved > 0 { 1e-6 } else { 0.0 }
    }
    fn steps(all: &[(String, f64, f64)]) -> Vec<String> {
        all.iter().map(|(col, x, y)| format!("{col} {} → {}{}", money(*x), money(*y), if *x != 0.0 && x.abs() > 1.0 { format!(" ({:+.2} %)", (y - x) / x * 100.0) } else { String::new() })).collect()
    }
    pub fn text(&self) -> String {
        if self.moved == 0 {
            return "nothing moves".into();
        }
        let mut parts = vec![];
        for (word, all) in [("in total", &self.totals), ("on average", &self.means)] {
            if !all.is_empty() {
                parts.push(format!("{word} {}", Self::steps(all).join(", ")));
            }
        }
        let when = self.span.as_ref().map(|(a, b)| if a == b { format!(", all of {a}") } else { format!(", {a} to {b}") }).unwrap_or_default();
        let rows = if self.rows.0 == self.rows.1 { format!("{} of {} rows move", self.moved, self.rows.0) } else { format!("{} rows move ({} before, {} now)", self.moved, self.rows.0, self.rows.1) };
        format!("{rows}{when}{}", if parts.is_empty() { "; no total changes".into() } else { format!("; {}", parts.join("; ")) })
    }
}

/// How the rows of an output become one number for all of it.
#[derive(Clone, Copy, PartialEq)]
enum Total {
    /// the rows that are shown add up
    Rows,
    /// the same question without groups
    Asked,
    /// neither is true: how high they are in the middle
    Mean,
    None,
}

fn total<'a>(p: &'a Program, question: &'a Question, col: &str) -> Total {
    let mut t = Checker::of_parts(p);
    let number = |ty: Ty| matches!(ty, Ty::Int | Ty::Dec | Ty::Float);
    if question.each.is_some() {
        let Ok(Some(r)) = t.root(question) else { return Total::None };
        let Some(item) = t.listed_items(question, r).into_iter().find(|i| i.name.as_deref() == Some(col)) else { return Total::None };
        let name = matches!(&item.expr.e, E::Path(p) if p.len() == 1 && t.finds(r, &p[0]).is_some());
        let own = |i: &crate::check::Info| number(i.ty) && !name && matches!(&i.sum, Sum::Flow(h) if h.iter().all(|h| *h == r.name));
        return if t.value(kept(item.expr), r).is_ok_and(|i| own(&i)) { Total::Rows } else { Total::None };
    }
    let Some(item) = question.items.iter().enumerate().find(|(n, i)| i.name.clone().unwrap_or_else(|| said(&i.expr, *n)) == col).map(|i| i.1) else { return Total::None };
    match t.number(&item.expr, None) {
        Ok(i) if t.adds(&item.expr, None, &i).is_ok() => Total::Rows,
        Ok(i) if !number(i.ty) => Total::None,
        Ok(_) if question.having.is_none() && !crate::groups::asks(question) => Total::Asked,
        Ok(_) => Total::Mean,
        Err(_) => Total::None,
    }
}

/// How the real numbers move: totals, and how many rows are not the same.
pub fn movement<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>, changes: &[Change<'a>], engine: &Engine) -> Result<Vec<Move>, String> {
    if changes.is_empty() {
        return Ok(vec![]);
    }
    (old.world, new.world) = (false, false);
    let mut script = both(old, new, changes)?;
    let mut kinds: Vec<Vec<Total>> = vec![];
    for (i, c) in changes.iter().enumerate() {
        kinds.push(c.numbers.iter().map(|n| match (total(old.p, &c.old.question, n), total(new.p, &c.new.question, n)) {
            (a, b) if a == b => a,
            (Total::None, _) | (_, Total::None) => Total::None,
            _ => Total::Mean,
        }).collect());
        let list = c.cols().iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        script += &format!("SELECT {i} AS change__, 'rows' AS side__, (SELECT count(*) FROM o{i}) AS before, (SELECT count(*) FROM (SELECT {list} FROM n{i} EXCEPT ALL SELECT {list} FROM o{i}) AS x) AS added, (SELECT count(*) FROM (SELECT {list} FROM o{i} EXCEPT ALL SELECT {list} FROM n{i}) AS x) AS lost;\n");
        if let Some(d) = c.dims.first() {
            let end = |f: &str| engine.d.maybe_text(&format!("{f}({})", q(d)));
            script += &format!("SELECT {i} AS change__, 'span' AS side__, {} AS first__, {} AS last__ FROM ((SELECT {list} FROM n{i} EXCEPT ALL SELECT {list} FROM o{i}) UNION ALL (SELECT {list} FROM o{i} EXCEPT ALL SELECT {list} FROM n{i})) AS x;\n", end("min"), end("max"));
        }
        let rows: Vec<String> = c.numbers.iter().zip(&kinds[i]).filter_map(|(n, k)| match k {
            Total::Rows => Some(format!("sum({0}) AS {0}", q(n))),
            Total::Mean => Some(format!("avg({0}) AS {0}", q(n))),
            _ => None,
        }).collect();
        if !rows.is_empty() {
            for (name, side) in [("o", "before"), ("n", "after")] {
                script += &format!("SELECT {i} AS change__, 'rows {side}' AS side__, {} FROM {name}{i};\n", rows.join(", "));
            }
        }
        if kinds[i].contains(&Total::Asked) {
            for (g, o, side) in [(&*old, c.old, "before"), (&*new, c.new, "after")] {
                let total: &'a Question = kept(Question { by: vec![], having: None, ..o.question.clone() });
                script += &format!("SELECT {i} AS change__, '{side}' AS side__, * FROM (\n{}\n) AS total;\n", g.question(total, None).map_err(|f| f.title)?.sql);
            }
        }
    }
    let found = engine.run(&script)?;
    let mut out = vec![];
    for (i, c) in changes.iter().enumerate() {
        let get = |side: &str| found.iter().find(|r| r["change__"] == i && r["side__"] == side);
        let Some(rows) = get("rows") else { continue };
        let n = |k: &str| rows[k].as_u64().unwrap_or(0);
        let day = |k: &str| get("span").and_then(|r| r[k].as_str()).filter(|s| s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-').map(|s| s[..10].to_string());
        let mut m = Move { name: c.name.clone(), moved: n("added").max(n("lost")), rows: (n("before"), n("before") + n("added") - n("lost")), totals: vec![], means: vec![], span: day("first__").zip(day("last__")) };
        let real = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
        for (col, kind) in c.numbers.iter().zip(&kinds[i]) {
            let (a, b) = if *kind == Total::Asked { (get("before"), get("after")) } else { (get("rows before"), get("rows after")) };
            if let (Some(x), Some(y)) = (a.and_then(|a| real(&a[col])), b.and_then(|b| real(&b[col])))
                && (x - y).abs() > 1e-9 * x.abs().max(1.0)
            {
                if *kind == Total::Mean { &mut m.means } else { &mut m.totals }.push((col.clone(), x, y));
            }
        }
        out.push(m);
    }
    Ok(out)
}

/// The smallest rows on which this guard of the old program stops and the new program goes on, and what it publishes then.
pub fn passing<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>, guard: &Guard<'a>, engine: &Engine) -> Result<Option<Card>, String> {
    let d = engine.d;
    (old.world, new.world) = (true, true);
    let (mut seen, mut touched) = (BTreeSet::new(), BTreeSet::new());
    crate::world::touched(old.p, guard.e, guard.x, &mut seen, &mut touched);
    // outputs that read the same sources tell what becomes of these rows, those with the fewest sources first
    let mine = sources_of(old.p, &touched);
    let mut outputs: Vec<(usize, &'a Output, BTreeSet<(String, String)>)> = new.p.outputs.iter().filter(|o| crate::world::untried(new.p, &o.question).is_none()).map(|o| (o, output_touches(new.p, o))).filter(|(_, t)| !mine.is_disjoint(&sources_of(new.p, t))).map(|(o, t)| (sources_of(new.p, &t).len(), o, t)).collect();
    outputs.sort_by_key(|o| o.0);
    outputs.truncate(3);
    for (_, _, t) in &outputs {
        touched.extend(t.iter().cloned());
    }
    // what the new program insists on for these rows
    for g in guards(new.p).iter().filter(|g| g.e.name == guard.e.name) {
        crate::world::touched(new.p, g.e, g.x, &mut BTreeSet::new(), &mut touched);
    }
    let mut used = sources_of(old.p, &touched);
    used.extend(sources_of(new.p, &touched));
    let mut all = tables(&[old.p, new.p], &used, true, d);
    if all.is_empty() {
        return Ok(None);
    }
    still(&mut all, &touched);
    let stops = crate::world::stops(old, guard).map_err(|f| f.title)?;
    let worlds = enough(&[old.p, new.p], &all, 20_000, d);
    let mut script = random(&all, worlds, seed(), d) + &clock(&[old.p, new.p], &all, d) + &escapes(&[old.p, new.p], &all, worlds, d) + &bad(&[new], &all) + &costs(&all, d);
    script += &format!("{} SELECT w__ FROM costs WHERE w__ IN (SELECT w__ FROM ({stops}) AS s) AND w__ NOT IN (SELECT w__ FROM bad) ORDER BY cost, w__ LIMIT 1;\n", d.temp("best"));
    for (i, t) in all.iter().enumerate() {
        script += &format!("SELECT {i} AS source__, {} FROM {} WHERE w__ IN (SELECT w__ FROM best) ORDER BY r__;\n", t.cells.iter().map(|c| c.read(d)).collect::<Vec<_>>().join(", "), world_name(&t.name));
    }
    let found = engine.run(&script)?;
    if found.is_empty() {
        return Ok(None);
    }
    let (stage, goal) = (Stage { old, new, engine, all: &all }, Goal::Passes { stops: &stops });
    let rows = stage.simplify(&goal, stage.shrink(&goal, rows_of(&all, found.iter()))?)?;
    // what is published for them
    let mut data: BTreeMap<String, Vec<(usize, Row)>> = BTreeMap::new();
    rows.iter().for_each(|(t, r)| data.entry(t.clone()).or_default().push((0, r.clone())));
    let mut script = given(&all, &data, d) + &clock(&[old.p, new.p], &all, d) + &escapes(&[old.p, new.p], &all, 1, d);
    let mut seen = vec![];
    for (i, (_, o, _)) in outputs.iter().enumerate() {
        let a = new.question(&o.question, None).map_err(|f| f.title)?;
        let cols = a.dims.iter().chain(&a.numbers).map(|c| q(c)).collect::<Vec<_>>().join(", ");
        script += &format!("SELECT {i} AS side__, {cols} FROM (\n{}\n) AS r ORDER BY {cols};\n", a.sql);
        seen.push(Seen { name: o.name.clone(), dims: a.dims, numbers: a.numbers, old: vec![], new: vec![] });
    }
    for mut r in engine.run(&script)? {
        if let Some(i) = r.as_object_mut().and_then(|o| o.remove("side__")).and_then(|i| i.as_u64()) {
            seen[i as usize].new.push(r);
        }
    }
    seen.retain(|s| !s.new.is_empty());
    let rows = rows.into_iter().map(|(t, mut r)| {
        r.retain(|c, _| touched.contains(&(t.clone(), c.clone())));
        (t, r)
    });
    Ok(Some(Card {
        outputs: seen,
        rows: rows.collect(),
        matters: vec![],
        ids: BTreeSet::new(),
        order: all.iter().flat_map(|t| t.cells.iter().map(|c| c.name.clone())).collect(),
        apart: BTreeSet::new(),
        share: 1.0,
    }))
}

/// A new output worked out on few rows: the smallest world in which its numbers say as much as they can.
pub fn worked<'a>(new: &mut Gen<'a>, o: &'a Output, engine: &Engine) -> Result<Option<Card>, String> {
    let d = engine.d;
    new.world = true;
    let (all, touched, _) = stage([(new.p, vec![o]), (new.p, vec![])], d);
    if all.is_empty() {
        return Ok(None);
    }
    let a = new.question(&o.question, None).map_err(|f| f.title)?;
    let worlds = enough(&[new.p], &all, 6_000, d);
    let mut script = random(&all, worlds, seed(), d) + &clock(&[new.p], &all, d) + &escapes(&[new.p], &all, worlds, d) + &format!("{}\n{};\n", d.temp("n"), a.sql) + &bad(&[new], &all);
    // nothing and zero say nothing, one says little; what is still missing is the smaller half of the story
    let gap = |n: &String| o.question.items.iter().any(|i| i.name.as_ref() == Some(n) && matches!(&i.expr.e, E::Call(k) if k.name == "waiting"));
    let score = a.numbers.iter().map(|n| format!("CASE WHEN {0} IS NULL OR {1} = '0' THEN 0 WHEN {1} = '1' THEN 1 ELSE {2} END", q(n), d.maybe_text(&q(n)), if gap(n) { 1 } else { 2 })).collect::<Vec<_>>().join(" + ");
    script += &costs(&all, d);
    script += &format!("{} SELECT s.w__ AS w__ FROM (SELECT w__, max({score}) AS score FROM n GROUP BY w__) AS s JOIN costs AS c USING (w__) WHERE w__ NOT IN (SELECT w__ FROM bad) ORDER BY s.score DESC, c.cost, w__ LIMIT 1;\n", d.temp("best"));
    for (i, t) in all.iter().enumerate() {
        script += &format!("SELECT {i} AS source__, {} FROM {} WHERE w__ IN (SELECT w__ FROM best) ORDER BY r__;\n", t.cells.iter().map(|c| c.read(d)).collect::<Vec<_>>().join(", "), world_name(&t.name));
    }
    let cols = a.dims.iter().chain(&a.numbers).map(|c| q(c)).collect::<Vec<_>>().join(", ");
    script += &format!("SELECT 'n' AS side__, {cols} FROM n WHERE w__ IN (SELECT w__ FROM best) ORDER BY {cols};\n");
    let found = engine.run(&script)?;
    let mut rows = rows_of(&all, found.iter().filter(|r| r["source__"].is_number()));
    let mut after: Vec<Value> = found.iter().filter(|r| r["side__"] == "n").cloned().collect();
    if after.is_empty() {
        return Ok(None);
    }
    // the fewest of these rows that say as much
    if rows.len() < 10 {
        let mut data: BTreeMap<String, Vec<(usize, Row)>> = BTreeMap::new();
        for w in 1..1usize << rows.len() {
            for (_, (t, r)) in rows.iter().enumerate().filter(|(n, _)| w & (1 << n) != 0) {
                data.entry(t.clone()).or_default().push((w, r.clone()));
            }
        }
        let script = given(&all, &data, d) + &clock(&[new.p], &all, d) + &escapes(&[new.p], &all, 1 << rows.len(), d) + &format!("{}\n{};\n", d.temp("n"), a.sql) + &bad(&[new], &all) + &format!("SELECT w__, max({score}) AS score FROM n WHERE w__ NOT IN (SELECT w__ FROM bad) GROUP BY w__;\nSELECT w__ AS of__, {cols} FROM n ORDER BY w__, {cols};\n");
        let found = engine.run(&script)?;
        let int = |v: &Value| v.as_u64().unwrap_or(0);
        let best = found.iter().filter(|r| r["w__"].is_number()).max_by_key(|r| (int(&r["score"]), std::cmp::Reverse((int(&r["w__"]).count_ones(), int(&r["w__"]))))).map(|r| int(&r["w__"]));
        if let Some(w) = best {
            after = found.iter().filter(|r| r["of__"].is_number() && int(&r["of__"]) == w).cloned().collect();
            rows = rows.into_iter().enumerate().filter(|(n, _)| w & (1 << n) != 0).map(|(_, r)| r).collect();
        }
    }
    for (t, r) in &mut rows {
        let table = all.iter().find(|x| x.name == *t).expect("known");
        r.retain(|c, _| touched.contains(&(t.clone(), c.clone())) && table.cells.iter().any(|x| x.name == *c && !x.clock));
    }
    Ok(Some(Card {
        outputs: vec![Seen { name: o.name.clone(), dims: a.dims.clone(), numbers: a.numbers.clone(), old: vec![], new: after }],
        rows,
        matters: vec![],
        ids: BTreeSet::new(),
        order: all.iter().flat_map(|t| t.cells.iter().map(|c| c.name.clone())).collect(),
        apart: BTreeSet::new(),
        share: 1.0,
    }))
}

/// The first look at an output that did not exist before: how many rows, and the newest ones.
pub fn look(new: &mut Gen, o: &Output, engine: &Engine) -> Result<(u64, Vec<String>), String> {
    new.world = false;
    let a = new.question(crate::check::kept(o.question.clone()), None).map_err(|f| f.title)?;
    let order = a.dims.first().map(|d| format!(" ORDER BY {}", new.d.sorted(&q(d), true))).unwrap_or_default();
    let script = format!("{}\n{};\nSELECT count(*) AS n FROM n;\nSELECT * FROM n{order} LIMIT 3;\n", new.d.temp("n"), a.sql);
    let rows = engine.run(&script)?;
    let cols: Vec<&String> = a.dims.iter().chain(&a.numbers).take(9).collect();
    Ok((rows.first().and_then(|r| r["n"].as_u64()).unwrap_or(0), rows.iter().skip(1).map(|r| row_text(r, &cols)).collect()))
}

pub fn money(x: f64) -> String {
    let s = if x.abs() < 10.0 { format!("{x:.4}") } else if x.abs() < 1000.0 { format!("{x:.2}") } else { format!("{x:.0}") };
    let (whole, rest) = s.split_once('.').unwrap_or((&s, ""));
    let digits: Vec<char> = whole.trim_start_matches('-').chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(*c);
    }
    let rest = rest.trim_end_matches('0');
    format!("{}{out}{}", if x < 0.0 { "-" } else { "" }, if rest.is_empty() { String::new() } else { format!(".{rest}") })
}

fn value(v: &Value) -> String {
    match v {
        Value::Null => "–".into(),
        Value::Number(n) => n.as_f64().map_or(n.to_string(), |x| format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string()),
        // a decimal comes as text from one engine
        Value::String(s) if s.contains('.') && s.parse::<f64>().is_ok() => s.trim_end_matches('0').trim_end_matches('.').to_string(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

pub fn row_text(r: &Value, cols: &[&String]) -> String {
    cols.iter().map(|k| format!("{k} {}", value(&r[k.as_str()]))).collect::<Vec<_>>().join(" · ")
}

impl Seen {
    /// Rows of the same group beside each other: only what moves.
    fn lines(&self) -> Vec<String> {
        let group = |r: &Value| self.dims.iter().map(|d| value(&r[d])).collect::<Vec<_>>().join(", ");
        let numbers: Vec<&String> = self.numbers.iter().collect();
        let head = |g: &str| if g.is_empty() { String::new() } else { format!("{g}: ") };
        let mut out = vec![];
        let mut rest: Vec<&Value> = self.new.iter().filter(|r| !self.old.contains(r)).collect();
        for o in self.old.iter().filter(|r| !self.new.contains(r)) {
            match rest.iter().position(|n| group(n) == group(o) && !self.dims.is_empty()) {
                Some(i) => {
                    let n = rest.remove(i);
                    let moved: Vec<String> = numbers.iter().filter(|c| o[c.as_str()] != n[c.as_str()]).map(|c| format!("{c} {} → {}", value(&o[c.as_str()]), value(&n[c.as_str()]))).collect();
                    out.push(format!("{}{}", head(&group(o)), moved.join(", ")));
                }
                None => out.push(format!("{}{} → no row", head(&group(o)), row_text(o, &numbers[..numbers.len().min(4)]))),
            }
        }
        out.extend(rest.iter().map(|n| format!("{}no row → {}", head(&group(n)), row_text(n, &numbers[..numbers.len().min(4)]))));
        out
    }
}

impl Card {
    /// The rows, and what every output says about them. `brief`: only the cells that decide.
    pub fn text(&self, margin: &str, most: usize, brief: bool) -> String {
        let mut s = String::new();
        let wide = self.rows.iter().map(|r| r.0.len()).chain(self.outputs.iter().take(most).map(|o| o.name.len())).max().unwrap_or(0);
        // a condition about a count takes many rows: the first ones say what they look like
        let shown = if self.rows.len() > 12 { 8 } else { self.rows.len() };
        for (n, (t, r)) in self.rows.iter().enumerate().take(shown) {
            let decides = |c: &String| self.matters.iter().any(|m| m.0 == n && m.1 == *c);
            // an id is worth reading where it finds another row of this example, or tells two rows of one source apart
            let finds = |c: &String| self.rows.iter().enumerate().any(|(m, o)| m != n && o.1.get(c) == r.get(c) && r.contains_key(c)) || self.rows.iter().filter(|o| o.0 == *t).count() > 1;
            let number = |c: &String| r.get(c).is_some_and(|v| v.parse::<i64>().is_ok());
            let wanted = |c: &String| decides(c) || if self.ids.contains(c) { finds(c) || (!brief && !number(c)) } else { !brief || self.apart.contains(&(t.clone(), c.clone())) };
            let mut cells: Vec<(&String, &String)> = r.iter().filter(|(c, _)| wanted(c)).collect();
            cells.sort_by_key(|(c, _)| self.order.iter().position(|o| o == *c));
            let cells: Vec<String> = cells.into_iter().map(|(c, v)| format!("{c} {}", if v == "NULL" { "–".into() } else { plain(v) })).collect();
            s += &format!("{margin}{t:<wide$}  {}\n", if cells.is_empty() { "one row".into() } else { cells.join(" · ") });
        }
        if shown < self.rows.len() {
            s += &format!("{margin}and {} more rows\n", self.rows.len() - shown);
        }
        for o in self.outputs.iter().take(most) {
            s += &format!("{margin}{:<wide$}  {}\n", o.name, o.lines().join(&format!("\n{margin}{:<wide$}  ", "")));
        }
        if self.outputs.len() > most && !brief {
            s += &format!("{margin}and {} more outputs\n", self.outputs.len() - most);
        }
        s
    }
    /// `status = cancelled, not paid, shipped`
    pub fn takes(&self) -> String {
        self.matters.iter().filter(|m| !self.ids.contains(&m.1)).map(|(_, c, v, not)| format!("{c} = {v}, not {}{}", not[..not.len().min(5)].join(", "), if not.len() > 5 { ", ..." } else { "" })).collect::<Vec<_>>().join(" · ")
    }
}
