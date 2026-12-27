//! Tiny databases, thousands at once: every source gets a column `w`, and one query answers for all of them.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::check::{Checker, Found, Ty, columns, find, first_name, kept, without, way};
use crate::db::{Database, Db};
use crate::sql::{Gen, at, paths_of, q};

/// One column of a source, with the few values that are worth trying, simplest first.
#[derive(Clone, Debug)]
pub struct Cell {
    pub name: String,
    pub ty: String,
    pub values: Vec<String>,
    /// so many of them are enough where only a few rows are side by side
    pub few: usize,
    /// what it holds where all rows of a world hold the same; of days and moments the same one in every source
    pub one: Vec<String>,
    /// bookkeeping (version, arrival): made from the row number
    pub clock: bool,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub cells: Vec<Cell>,
    pub key: Vec<String>,
    /// only one row per key may exist
    pub unique: bool,
    /// the day all these tables live in
    pub now: String,
    /// so many rows in a crowded world: a condition asks for a count or a place
    pub rows: i64,
}

pub fn world_name(source: &str) -> String {
    // `a.b_c` and `a_b.c` are two tables
    format!("w_{}_{}", crate::native::flat_name(source), &crate::show::fingerprint(source)[..4])
}

/// The rows that a text of SQL gives, for all worlds.
pub fn foreign_name(meaning: &str) -> String {
    format!("s_{}", &crate::show::fingerprint(meaning)[..8])
}

/// A text of SQL that somebody needs here.
struct Text<'a> {
    p: &'a Program,
    e: &'a Entity,
    own: &'a Own,
    name: String,
}

/// The sources that a text reads, itself or through its holes, and the things written in SQL among those.
fn inside(p: &Program, own: &Own) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut seen, mut out) = (BTreeSet::new(), BTreeSet::new());
    own_touched(p, own, &mut seen, &mut out);
    let texts = seen.iter().filter_map(|s| s.strip_prefix("rows of ")).filter(|n| p.entity(n).is_some_and(|e| matches!(e.from, From::Sql { .. }))).map(str::to_string).collect();
    (sources_of(p, &out), texts)
}

/// Every source that a text reads, itself or through its holes.
pub fn sources_inside(p: &Program, own: &Own) -> BTreeSet<String> {
    inside(p, own).0
}

/// Every text of SQL that these programs need here, those first that others read. A text knows nothing of worlds, so it runs once in
/// each of them.
fn foreign<'a>(programs: &[&'a Program], all: &[Table], d: Db) -> Vec<Text<'a>> {
    fn depth(p: &Program, e: &Entity) -> usize {
        let From::Sql { own, .. } = &e.from else { return 0 };
        1 + inside(p, own).1.iter().filter_map(|n| p.entity(n)).map(|e| depth(p, e)).max().unwrap_or(0)
    }
    let mut out: Vec<(usize, Text<'a>)> = vec![];
    for p in programs {
        let g = Gen::new(p, d);
        for e in &p.entities {
            let From::Sql { own, .. } = &e.from else { continue };
            let here = |s: &String| all.iter().any(|t| t.name == *s) || p.clock.as_ref().is_some_and(|c| c.0 == *s);
            if untried_text(e).is_none() && inside(p, own).0.iter().all(here) {
                let name = foreign_name(&g.own_meaning(own));
                if !out.iter().any(|o| o.1.name == name) {
                    out.push((depth(p, e), Text { p, e, own, name }));
                }
            }
        }
    }
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|o| o.1).collect()
}

/// Why this text cannot run in a tiny database.
fn untried_text(e: &Entity) -> Option<String> {
    let From::Sql { own, .. } = &e.from else { return None };
    let n = &e.name;
    if let Some(u) = own.unknown.first() {
        return Some(format!("`{n}` reads `{u}`, which is described nowhere"));
    }
    if let Some(o) = own.objects.first() {
        return Some(format!("`{n}` uses `{o}`, which only the engine knows"));
    }
    if let Some(f) = own.moody() {
        return Some(format!("`{n}` calls `{f}`, which can say something else every time"));
    }
    own.fixed().map(|s| format!("`{n}` reads `{s}` in a way that no other rows can take its place"))
}

/// Why tiny databases cannot show what this question answers.
pub fn untried(p: &Program, question: &Question) -> Option<String> {
    let mut seen = BTreeSet::new();
    question_touched(p, question, &mut seen, &mut BTreeSet::new());
    if let Some(f) = seen.iter().find_map(|s| s.strip_prefix("asks the engine ")) {
        return Some(format!("`{f}` can say something else every time"));
    }
    if let Some(o) = seen.iter().find_map(|s| s.strip_prefix("asks the object ")) {
        return Some(format!("it asks `{o}`, which only the engine knows"));
    }
    seen.iter().filter_map(|s| s.strip_prefix("rows of ")).filter_map(|n| p.entity(n)).find_map(untried_text)
}

/// So many worlds are worth making.
pub fn enough(programs: &[&Program], all: &[Table], worlds: usize, d: Db) -> usize {
    if foreign(programs, all, d).is_empty() { worlds } else { worlds.min(300) }
}

/// Runs every text of SQL in the worlds `0..n`.
pub fn escapes(programs: &[&Program], all: &[Table], n: usize, d: Db) -> String {
    let mut s = String::new();
    for t in foreign(programs, all, d) {
        let mut g = Gen::new(t.p, d);
        g.world = true;
        let cols = columns(t.p, t.e).iter().map(|c| q(&c.name)).collect::<Vec<_>>().join(", ");
        // the answers of its questions, for all worlds at once
        let mut holes = vec![];
        for (i, question) in t.own.questions().enumerate() {
            let Ok(a) = g.question(question, None) else { continue };
            let name = format!("{}_h{i}", t.name);
            s += &format!("{}\n{};\n", d.temp(&name), a.sql);
            holes.push(format!("(SELECT {} FROM {name} WHERE w__ = ", a.dims.iter().chain(&a.numbers).map(|c| q(c)).collect::<Vec<_>>().join(", ")));
        }
        let run = |w: i64| {
            let mut out = String::new();
            let mut hole = holes.iter();
            for p in &t.own.pieces {
                match p {
                    Piece::Text(x) => out += x,
                    Piece::Name(n, _) => out += n,
                    Piece::Column { short, .. } => out += short,
                    Piece::Now => out += &g.moment(&format!("{} 08:00:00", present(all))),
                    Piece::Rows(_) => out += &format!("{}{w})", hole.next().map_or("(SELECT ", String::as_str)),
                    Piece::Source(x) if t.p.clock.as_ref().is_some_and(|c| c.0 == x.name) => out += &(world_name(&x.name) + &x.alias),
                    Piece::Source(x) => {
                        let table = all.iter().find(|t| t.name == x.name).expect("asked before");
                        let list = |v: &[String]| v.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
                        let rows = format!("SELECT {} FROM {} WHERE w__ = {w}", list(&table.cells.iter().map(|c| c.name.clone()).collect::<Vec<_>>()), world_name(&x.name));
                        // what the engine throws away when it likes, FINAL never shows
                        let last = t.p.source(&x.name).filter(|s| x.last && !s.key.is_empty()).and_then(|s| Some(d.one_of_each(&rows, &list(&s.key), &q(s.arrives.as_ref()?), true)));
                        out += &format!("({}){}", last.unwrap_or(rows), x.alias);
                    }
                }
            }
            g.own_table(t.own, &out)
        };
        s += &format!("{} SELECT 0 AS w__, {cols} FROM {} AS t LIMIT 0;\n", d.temp(&t.name), run(-1));
        for w in 0..n {
            s += &format!("INSERT INTO {} SELECT {w}, {cols} FROM {} AS t;\n", t.name, run(w as i64));
        }
    }
    s
}

/// Source columns that a value is made of.
pub fn touched(p: &Program, e: &Entity, x: &X, seen: &mut BTreeSet<String>, out: &mut BTreeSet<(String, String)>) {
    if !seen.insert(format!("{}|{}", e.name, crate::show::canon(x))) {
        return;
    }
    rows_touched(p, e, seen, out);
    match &x.e {
        E::Path(path) if path.len() > 1 && path[0] == e.name && way(p, e, path).is_none() => touched(p, e, &X { e: E::Path(path[1..].to_vec()), span: x.span }, seen, out),
        E::Path(path) if !path.is_empty() => match way(p, e, path) {
            Some(Found::Column(c)) => match &e.from {
                From::Source { name, .. } => {
                    out.insert((name.clone(), c.name.clone()));
                }
                From::Pair { a, b, .. } => {
                    for side in [a, b].into_iter().filter_map(|s| p.entity(s)).filter(|s| s.key.contains(&c.name)) {
                        touched(p, side, x, seen, out);
                    }
                }
                From::Sql { .. } => (),
            },
            Some(Found::Attr(a)) => touched(p, e, &a.expr, seen, out),
            Some(Found::Link(l)) => {
                if let Some(to) = p.entity(&l.to) {
                    for k in l.on.iter().chain(&l.as_of) {
                        touched(p, e, k, seen, out);
                    }
                    for k in &to.key {
                        if l.on.is_empty() {
                            touched(p, e, &at(x.span, &[k]), seen, out);
                        }
                        touched(p, to, &at(x.span, &[k]), seen, out);
                    }
                    touched(p, to, &X { e: E::Path(path[1..].to_vec()), span: x.span }, seen, out);
                }
            }
            None => (),
        },
        E::Call(c) => {
            if c.moody() {
                seen.insert(format!("asks the engine {}", crate::show::show(x)));
            }
            seen.extend(c.objects.iter().map(|o| format!("asks the object {o}")));
            let child = first_name(x).and_then(|n| p.entity(&n)).filter(|k| c.per.is_none() && find(p, e, &k.name).is_none() && k.name != e.name);
            if let Some(k) = child {
                for y in x.parts() {
                    touched(p, k, &without(y, &k.name), seen, out);
                }
                if let Some(l) = k.links.iter().find(|l| l.to == e.name) {
                    l.on.iter().for_each(|y| touched(p, k, y, seen, out));
                }
            } else {
                x.parts().into_iter().for_each(|y| touched(p, e, y, seen, out));
            }
        }
        _ => x.parts().into_iter().for_each(|y| touched(p, e, y, seen, out)),
    }
}

/// What decides which rows an entity has.
fn rows_touched(p: &Program, e: &Entity, seen: &mut BTreeSet<String>, out: &mut BTreeSet<(String, String)>) {
    if !seen.insert(format!("rows of {}", e.name)) {
        return;
    }
    match &e.from {
        From::Source { name, only, .. } => {
            out.extend(e.key.iter().map(|k| (name.clone(), k.clone())));
            if let Some(o) = only {
                touched(p, e, o, seen, out);
            }
        }
        From::Pair { a, b, only } => {
            for s in [a, b].into_iter().filter_map(|s| p.entity(s)) {
                rows_touched(p, s, seen, out);
            }
            touched(p, e, only, seen, out);
        }
        From::Sql { own, .. } => own_touched(p, own, seen, out),
    }
    if let Some(c) = &e.counts {
        touched(p, e, c, seen, out);
    }
    for l in e.links.iter().filter(|l| l.whole) {
        if let Some(w) = p.entity(&l.to) {
            rows_touched(p, w, seen, out);
        }
    }
}

/// The columns that a text of SQL names, and everything behind its holes.
fn own_touched(p: &Program, own: &Own, seen: &mut BTreeSet<String>, out: &mut BTreeSet<(String, String)>) {
    let names = crate::native::names(&own.text(), own.backslash());
    for s in own.sources().into_iter().filter_map(|s| p.source(s)) {
        let said: Vec<&Column> = s.columns.iter().filter(|c| names.iter().any(|n| n.name == "*" || crate::native::last_part(&n.name) == c.name)).collect();
        // `select count() from raw.orders` reads it too
        out.extend(said.iter().copied().chain(s.columns.first().filter(|_| said.is_empty())).map(|c| (s.name.clone(), c.name.clone())));
    }
    own.questions().for_each(|question| question_touched(p, question, seen, out));
}

/// The source columns behind an output.
pub fn output_touches(p: &Program, o: &Output) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    question_touched(p, &o.question, &mut BTreeSet::new(), &mut out);
    out
}

/// What only the engine can answer, in a number over many rows.
fn asks_engine(p: &Program, x: &X, of_rows: bool, seen: &mut BTreeSet<String>) {
    match &x.e {
        // inside of a sum stand names of rows, also when a number has the same one: `measure copies = sum(copies)`
        E::Path(path) if path.len() == 1 && !of_rows => {
            if let Some(m) = p.measure(&path[0]) {
                asks_engine(p, &m.expr, false, seen);
            }
        }
        E::Call(c) => {
            if c.moody() {
                seen.insert(format!("asks the engine {}", crate::show::show(x)));
            }
            seen.extend(c.objects.iter().map(|o| format!("asks the object {o}")));
            x.parts().into_iter().for_each(|y| asks_engine(p, y, of_rows || c.gathers(), seen));
        }
        _ => x.parts().into_iter().for_each(|y| asks_engine(p, y, of_rows, seen)),
    }
}

fn question_touched(p: &Program, question: &Question, seen: &mut BTreeSet<String>, out: &mut BTreeSet<(String, String)>) {
    question.items.iter().map(|i| &i.expr).chain(&question.having).for_each(|x| asks_engine(p, x, false, seen));
    let types = Checker::of_parts(p);
    let mut one = |x: &X, home: &Entity| touched(p, home, x, seen, out);
    let Ok(root) = types.root(question) else { return };
    if let Some(r) = root.filter(|_| question.each.is_some()) {
        one(&X { e: E::Bool(true), span: question.span }, r);
        types.listed_items(question, r).iter().map(|i| &i.expr).chain(&question.only).for_each(|x| one(x, r));
        return;
    }
    let mut leaves = vec![];
    for x in question.items.iter().map(|i| &i.expr).chain(&question.having) {
        types.leaves(x, None, &mut leaves);
    }
    for (home, x) in leaves {
        x.parts().into_iter().for_each(|y| one(y, home));
        one(&X { e: E::Bool(true), span: x.span }, home);
        for d in question.by.iter().map(|d| &d.expr).chain(&question.only) {
            if let Ok(d) = types.place(d, home, root) {
                one(&d, home);
            }
        }
    }
}

/// The columns behind one question.
pub fn asked(p: &Program, q: &Question) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    question_touched(p, q, &mut BTreeSet::new(), &mut out);
    out
}

/// Every column of a source that anything in this program asks for.
pub fn used(p: &Program) -> BTreeSet<(String, String)> {
    let (mut seen, mut out) = (BTreeSet::new(), BTreeSet::new());
    for e in &p.entities {
        rows_touched(p, e, &mut seen, &mut out);
        if let From::Source { name, latest: Some(l), .. } = &e.from {
            out.insert((name.clone(), l.clone()));
        }
        let links = e.links.iter().flat_map(|l| l.on.iter().chain(&l.as_of));
        for x in e.attrs.iter().map(|a| &a.expr).chain(e.requires.iter().map(|r| &r.0)).chain(links) {
            touched(p, e, x, &mut seen, &mut out);
        }
        for l in e.links.iter().filter(|l| l.on.is_empty()) {
            for k in p.entity(&l.to).iter().flat_map(|t| &t.key) {
                touched(p, e, &at(l.span, &[k]), &mut seen, &mut out);
            }
        }
        if let Some(t) = &e.time {
            touched(p, e, &at(e.span, &[t]), &mut seen, &mut out);
        }
    }
    for m in &p.measures {
        if let Some(e) = p.entity(&m.entity) {
            touched(p, e, &m.expr, &mut seen, &mut out);
        }
    }
    p.outputs.iter().map(|o| &o.question).chain(p.claims.iter().map(|c| &c.question)).for_each(|q| question_touched(p, q, &mut seen, &mut out));
    // the engine's own objects say what they read, not which columns
    for s in p.sources.iter().filter(|s| p.objects.iter().any(|o| o.reads.contains(&s.name) || o.follows.iter().any(|f| f.0 == s.name))) {
        out.extend(s.columns.iter().map(|c| (s.name.clone(), c.name.clone())));
    }
    for s in p.sources.iter().filter(|s| out.iter().any(|o| o.0 == s.name)).collect::<Vec<_>>() {
        let units = s.columns.iter().filter(|c| out.contains(&(s.name.clone(), c.name.clone()))).filter_map(|c| c.unit.as_ref()).flat_map(|u| u.over.iter().chain(&u.under)).cloned().collect::<Vec<_>>();
        out.extend(s.arrives.iter().chain(&s.key).cloned().chain(units).map(|c| (s.name.clone(), c)));
    }
    out.extend(p.clock.clone());
    out
}

/// The source column that a value is read from, as it is.
fn column(p: &Program, e: &Entity, x: &X) -> Option<(String, String)> {
    match &x.e {
        E::Path(path) if !path.is_empty() => match way(p, e, path)? {
            Found::Column(c) => match &e.from {
                From::Source { name, .. } => Some((name.clone(), c.name.clone())),
                _ => None,
            },
            Found::Attr(a) => column(p, e, &a.expr),
            Found::Link(l) => column(p, p.entity(&l.to)?, &X { e: E::Path(path[1..].to_vec()), span: x.span }),
        },
        E::Else(a, _) => column(p, e, a),
        E::Call(c) if c.args.len() == 1 && c.per.is_none() => column(p, e, &c.args[0]),
        _ => None,
    }
}

/// `country else 'unknown'`: source, column, `unknown`.
pub fn words_for_missing(p: &Program) -> BTreeSet<(String, String, String)> {
    fn walk(p: &Program, e: &Entity, x: &X, out: &mut BTreeSet<(String, String, String)>) {
        if let E::Else(a, b) = &x.e
            && let E::Text(t) = &b.e
            && let Some((s, c)) = column(p, e, a)
        {
            out.insert((s, c, t.clone()));
        }
        x.parts().into_iter().for_each(|y| walk(p, e, y, out));
    }
    let mut out = BTreeSet::new();
    for e in &p.entities {
        e.attrs.iter().for_each(|a| walk(p, e, &a.expr, &mut out));
    }
    let types = Checker::of_parts(p);
    for o in &p.outputs {
        if let Ok(Some(r)) = types.root(&o.question) {
            o.question.by.iter().chain(&o.question.items).for_each(|i| walk(p, r, &i.expr, &mut out));
        }
    }
    out
}

/// The days that a column of a source is compared with: source, column, day.
pub fn days_asked(p: &Program) -> BTreeSet<(String, String, String)> {
    fn walk(p: &Program, e: &Entity, x: &X, out: &mut BTreeSet<(String, String, String)>) {
        let mut pair = |a: &X, b: &X| {
            if let E::Date(d) = &b.e
                && let Some((s, c)) = column(p, e, a)
            {
                out.insert((s, c, d.clone()));
            }
        };
        match &x.e {
            E::Bin("=" | "!=" | "<" | ">" | "<=" | ">=", a, b) => {
                pair(a, b);
                pair(b, a);
            }
            E::In(a, l, ..) => l.iter().for_each(|b| pair(a, b)),
            E::Between(a, b, c) => [b, c].into_iter().for_each(|b| pair(a, b)),
            _ => (),
        }
        x.parts().into_iter().for_each(|y| walk(p, e, y, out));
    }
    let mut out = BTreeSet::new();
    for e in &p.entities {
        let only = match &e.from {
            From::Source { only, .. } => only.as_ref(),
            From::Pair { only, .. } => Some(only),
            From::Sql { .. } => None,
        };
        e.attrs.iter().map(|a| &a.expr).chain(&e.counts).chain(only).chain(e.requires.iter().map(|r| &r.0)).for_each(|x| walk(p, e, x, &mut out));
    }
    for m in &p.measures {
        if let Some(e) = p.entity(&m.entity) {
            walk(p, e, &m.expr, &mut out);
        }
    }
    let types = Checker::of_parts(p);
    for q in p.outputs.iter().map(|o| &o.question) {
        if let Ok(Some(r)) = types.root(q) {
            q.by.iter().chain(&q.items).map(|i| &i.expr).chain(&q.only).for_each(|x| walk(p, r, x, &mut out));
        }
    }
    out
}

/// What it takes to see that a condition changed: constants near the values they are compared with, moments at a distance
/// from each other, and enough rows for a count or a place.
#[derive(Default)]
struct Near {
    /// constants for a source column; `true`: the ones beside it are worth trying too
    values: BTreeMap<(String, String), BTreeMap<String, bool>>,
    /// days of dated rules, and days that something is compared with
    days: BTreeSet<String>,
    /// seconds between two moments
    apart: BTreeSet<i64>,
    /// months between two periods
    months: BTreeSet<i64>,
    /// so many rows side by side
    rows: i64,
    /// words of the calendar that decide something: `hour`, `weekday`, `year`
    calendar: BTreeSet<String>,
    /// the constant is the smallest amount that rounding moves
    fine: bool,
    /// so many pairs of columns are compared with each other
    pairs: usize,
}

const DAY: i64 = 86_400;

/// Stands for the constants of the other side of a comparison.
const PAIR: char = '§';

/// A constant as text: `12`, `-1`, `'paid'`.
fn constant(x: &X) -> Option<String> {
    match &x.e {
        E::Num(n) => Some(n.clone()),
        E::Neg(a) => match &a.e {
            E::Num(n) => Some(format!("-{n}")),
            _ => None,
        },
        E::Text(t) => Some(format!("'{}'", t.replace('\'', "''"))),
        _ => None,
    }
}

/// What is compared here with a constant.
fn compares(x: &X) -> Vec<(&X, String)> {
    let mut out = vec![];
    let mut pair = |a, b: &X| out.extend(constant(b).map(|v| (a, v)));
    match &x.e {
        E::Bin("=" | "!=" | "<" | ">" | "<=" | ">=", a, b) => {
            pair(&**a, b);
            pair(b, a);
        }
        E::In(a, l, ..) => l.iter().for_each(|v| pair(a, v)),
        E::Between(a, b, c) => {
            pair(&**a, b);
            pair(a, c);
        }
        // what is like the pattern: with nothing and with something for its wild cards
        E::Like(a, b, _) => {
            if let E::Text(t) = &b.e {
                out.extend(["", "x"].map(|w| (&**a, format!("'{}'", fits(t, w).replace('\'', "''")))));
            }
        }
        E::Call(c) if matches!(c.name.as_str(), "greatest" | "least") => c.args.iter().for_each(|b| c.args.iter().for_each(|a| pair(a, b))),
        E::Call(c) if c.name == "abs" => out.push((&c.args[0], "0".into())),
        _ => (),
    }
    out
}

/// The pattern of a `like` with `w` for each of its wild cards.
fn fits(pattern: &str, w: &str) -> String {
    let (mut out, mut signs) = (String::new(), pattern.chars());
    while let Some(c) = signs.next() {
        match c {
            '%' | '_' => out += w,
            '\\' => out.extend(signs.next()),
            c => out.push(c),
        }
    }
    out
}

fn rounds(f: &str) -> bool {
    matches!(f, "round" | "floor" | "ceil" | "int")
}

impl Near {
    /// A value of one row is compared with a constant: what do the columns behind it have to hold to make a difference?
    /// `whole`: the constant is the value itself, not a part of a formula.
    fn compared<'a>(&mut self, t: &mut Checker<'a>, e: &'a Entity, x: &'a X, v: &str, whole: bool) {
        let p = t.p;
        let n = v.parse::<i64>().ok();
        let count = |n: Option<i64>| n.filter(|n| *n > 0).map_or(0, |n| n + 1);
        match &x.e {
            E::Path(path) if !path.is_empty() => match way(p, e, path) {
                Some(Found::Column(c)) => match &e.from {
                    From::Source { name, .. } => {
                        // a rate stays near one, or the product would never come near the constant
                        let rate = !whole && c.unit.as_ref().is_some_and(|u| !u.under.is_empty());
                        let to = self.values.entry((name.clone(), c.name.clone())).or_default();
                        match v.parse::<f64>() {
                            Ok(_) if rate => _ = to.entry("1".into()).or_insert(false),
                            // a share: so many of a hundred, and the rest of them
                            Ok(x) if !whole && !self.fine && x.fract() != 0.0 && x.abs() < 1.0 => [100.0 * x, 100.0 - 100.0 * x].into_iter().for_each(|x| _ = to.entry(number(x)).or_insert(false)),
                            _ => _ = to.insert(v.to_string(), true),
                        }
                    }
                    From::Pair { a, b, .. } => {
                        if let Some(side) = [a, b].into_iter().filter_map(|s| p.entity(s)).find(|s| s.key.contains(&c.name)) {
                            self.compared(t, side, x, v, whole);
                        }
                    }
                    From::Sql { .. } => (),
                },
                Some(Found::Attr(a)) => self.compared(t, e, &a.expr, v, whole),
                Some(Found::Link(l)) if path.len() > 1 => {
                    if let Some(to) = p.entity(&l.to) {
                        self.compared(t, to, crate::check::kept(X { e: E::Path(path[1..].to_vec()), span: x.span }), v, whole);
                    }
                }
                None if path.len() > 1 && path[0] == e.name => self.compared(t, e, crate::check::kept(X { e: E::Path(path[1..].to_vec()), span: x.span }), v, whole),
                _ => (),
            },
            E::Else(a, _) => self.compared(t, e, a, v, whole),
            E::Until(a, _, b, _) => [a, b].into_iter().for_each(|x| self.compared(t, e, x, v, whole)),
            E::Case(w, o) => w.iter().map(|w| &w.1).chain(o.as_deref()).for_each(|x| self.compared(t, e, x, v, whole)),
            E::Neg(a) => self.compared(t, e, a, &v.strip_prefix('-').map_or(format!("-{v}"), str::to_string), whole),
            E::Bin("-", a, b) if [a, b].iter().all(|x| t.value(x, e).is_ok_and(|i| i.ty == Ty::Date)) => self.apart(n, DAY),
            E::Bin("+" | "-" | "*" | "/" | "%", a, b) => [a, b].into_iter().filter(|x| constant(x).is_none()).for_each(|x| self.compared(t, e, x, v, false)),
            E::Call(c) => match c.name.as_str() {
                "hour" | "weekday" => {
                    self.calendar.insert(c.name.clone());
                }
                "hours" => self.apart(n, 3600),
                "minutes" => self.apart(n, 60),
                "seconds" => self.apart(n, 1),
                "length" => (n.unwrap_or(0) - 1..=n.unwrap_or(0) + 1).filter(|n| (0..40).contains(n)).for_each(|n| self.compared(t, e, &c.args[0], &format!("'{}'", "A".repeat(n as usize)), whole)),
                "count" | "rank" | "row" => self.rows = self.rows.max(count(n)),
                _ => {
                    // over the rows of another thing
                    let child = first_name(x).and_then(|n| p.entity(&n)).filter(|k| c.per.is_none() && find(p, e, &k.name).is_none() && k.name != e.name);
                    let same = !matches!(c.name.as_str(), "sum" | "split");
                    for a in c.args.iter().take(if c.name == "split" { 2 } else { c.args.len() }) {
                        match child {
                            Some(k) => self.compared(t, k, crate::check::kept(without(a, &k.name)), v, whole && same),
                            None if constant(a).is_none() => self.compared(t, e, a, v, whole && same),
                            None => (),
                        }
                    }
                }
            },
            _ => (),
        }
    }

    /// `round(x, 2)`: twice 0.004 is nothing when each is rounded, and a cent when their sum is.
    fn rounded<'a>(&mut self, t: &mut Checker<'a>, e: &'a Entity, x: &'a X, c: &Call) {
        let n = c.args.get(1).and_then(constant).map_or(Some(0), |n| n.parse::<i32>().ok());
        if let Some(n) = n.filter(|n| rounds(&c.name) && (0..5).contains(n)) {
            self.fine = true;
            // below nothing, up is not away from it
            [5.0, -5.0].into_iter().for_each(|half| self.compared(t, e, x, &number(half * 10f64.powi(-n - 1)), true));
            self.fine = false;
        }
    }

    /// Columns with one mark share their constants.
    fn share(&mut self) {
        let mut marks: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (c, all) in &self.values {
            all.keys().filter(|v| v.contains(PAIR)).for_each(|m| marks.entry(m.trim_start_matches('-').into()).or_default().push(c.clone()));
        }
        for both in marks.into_values() {
            let all: BTreeMap<String, bool> = both.iter().flat_map(|c| self.values[c].clone()).collect();
            both.iter().for_each(|c| self.values.get_mut(c).expect("just seen").extend(all.clone()));
        }
        self.values.values_mut().for_each(|v| v.retain(|v, _| !v.contains(PAIR)));
    }

    fn apart(&mut self, n: Option<i64>, unit: i64) {
        if let Some(n) = n.filter(|n| n.abs() * unit < 4000 * DAY) {
            self.apart.extend([n, n - 1, n + 1].into_iter().filter(|n| *n != 0).map(|n| n * unit));
        }
    }

    /// A number over many rows is compared with a constant.
    fn compared_number<'a>(&mut self, t: &mut Checker<'a>, home: Option<&'a Entity>, x: &'a X, v: &str) {
        let p = t.p;
        match &x.e {
            E::Path(path) if path.len() == 1 => {
                if let Some(m) = p.measure(&path[0]) {
                    self.compared_number(t, p.entity(&m.entity).or(home), &m.expr, v);
                }
            }
            E::Call(c) if matches!(c.name.as_str(), "count" | "rank" | "waiting") => {
                let n = v.parse::<i64>().ok().filter(|n| *n > 0).map_or(0, |n| n + 1);
                // the fourth place among counts takes groups of four, three, two and one row
                let mut leaves = vec![];
                t.leaves(x, home, &mut leaves);
                let counts = c.name == "rank" && leaves.iter().any(|l| matches!(&l.1.e, E::Call(c) if c.name == "count"));
                self.rows = self.rows.max(if counts { n * (n + 1) / 2 } else { n });
            }
            E::Call(c) if !c.of_groups() && c.name != "complete" && c.gathers() => {
                if let (Some(e), Some(a)) = (home, c.args.first()) {
                    self.compared(t, e, a, v, c.name != "sum");
                }
            }
            _ => x.parts().into_iter().filter(|y| constant(y).is_none()).for_each(|y| self.compared_number(t, home, y, v)),
        }
    }

    /// Every condition in a value of one row.
    fn row<'a>(&mut self, t: &mut Checker<'a>, e: &'a Entity, x: &'a X) {
        if let E::Date(d) | E::Until(_, d, _, _) = &x.e {
            self.days.insert(d.clone());
        }
        // `day + 30`
        if let E::Bin("+" | "-", a, b) = &x.e
            && let Some(n) = constant(b).and_then(|n| n.parse::<i64>().ok())
            && t.value(a, e).is_ok_and(|i| i.ty == Ty::Date)
        {
            self.apart(Some(n), DAY);
        }
        if let E::Call(c) = &x.e
            && matches!(c.name.as_str(), "year" | "quarter")
        {
            self.calendar.insert("year".into());
        }
        for (a, v) in compares(x) {
            self.compared(t, e, a, &v, true);
        }
        // `total = amount`: what is worth trying for one is worth trying for the other
        if let E::Bin("=" | "!=" | "<" | ">" | "<=" | ">=", a, b) = &x.e
            && [a, b].iter().all(|x| constant(x).is_none())
        {
            self.pairs += 1;
            let mark = format!("{PAIR}{}", self.pairs);
            [a, b].into_iter().for_each(|x| self.compared(t, e, x, &mark, true));
        }
        // what the engine's own text compares it with
        if let E::Call(c) = &x.e {
            c.args.first().into_iter().for_each(|a| self.rounded(t, e, a, c));
            for (a, v) in c.args.iter().flat_map(|a| crate::native::constants(&c.text.join(" "), true).into_iter().map(move |v| (a, v))) {
                self.compared(t, e, a, &v, true);
            }
        }
        // what stands in an aggregate over another thing is about its rows
        let child = first_name(x).and_then(|n| t.p.entity(&n)).filter(|k| matches!(&x.e, E::Call(c) if c.per.is_none() && (c.many || c.native().is_none())) && find(t.p, e, &k.name).is_none() && k.name != e.name);
        for y in x.parts() {
            match child {
                Some(k) => self.row(t, k, crate::check::kept(without(y, &k.name))),
                None => self.row(t, e, y),
            }
        }
    }

    /// Every condition in a number over many rows; `q`: the question that asks it.
    fn number<'a>(&mut self, t: &mut Checker<'a>, home: Option<&'a Entity>, x: &'a X, q: Option<&'a Question>) {
        let p = t.p;
        for (a, v) in compares(x) {
            // a name after `by`
            if let (E::Path(n), Some(q)) = (&a.e, q)
                && n[0].is_empty()
            {
                let by = q.by.iter().enumerate().find(|(i, d)| d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, *i)) == n[1]);
                if let (Some((_, d)), Ok(Some(r))) = (by, t.root(q)) {
                    self.compared(t, r, &d.expr, &v, true);
                }
                continue;
            }
            self.compared_number(t, home, a, &v);
        }
        match &x.e {
            E::Date(d) => {
                self.days.insert(d.clone());
            }
            E::Path(path) if path.len() == 1 => {
                if let Some(m) = p.measure(&path[0]) {
                    self.number(t, p.entity(&m.entity).or(home), &m.expr, None);
                }
            }
            E::Call(c) if c.per.is_none() && !c.of_groups() && c.gathers() => {
                if let Some(e) = home {
                    x.parts().into_iter().for_each(|y| self.row(t, e, y));
                }
            }
            E::Call(c) => {
                if rounds(&c.name) {
                    let mut leaves = vec![];
                    t.leaves(&c.args[0], home, &mut leaves);
                    for (e, l) in leaves {
                        if let E::Call(k) = &l.e {
                            k.args.first().into_iter().for_each(|a| self.rounded(t, e, a, c));
                        }
                    }
                }
                let n = c.args.get(1).and_then(constant).and_then(|n| n.parse::<i64>().ok());
                match (c.name.as_str(), q.and_then(Checker::time_dim).map(|t| t.1).as_deref()) {
                    ("trailing", _) => self.apart(n.map(|n| n - 1), DAY),
                    ("previous", Some("day")) => self.apart(n.or(Some(1)), DAY),
                    ("previous", Some("week")) => self.apart(n.or(Some(1)), 7 * DAY),
                    ("previous", Some(word)) => {
                        let one = match word {
                            "month" => 1,
                            "quarter" => 3,
                            _ => 12,
                        };
                        self.months.extend([n.unwrap_or(1) * one, (n.unwrap_or(1) + 1) * one]);
                    }
                    _ => (),
                }
                self.calendar.extend(c.per.iter().flat_map(|p| &p.0).filter(|y| matches!(&y.e, E::Path(n) if n == &["year"] || n == &["quarter"])).map(|_| "year".to_string()));
                c.args.iter().for_each(|y| self.number(t, home, y, q));
            }
            _ => x.parts().into_iter().for_each(|y| self.number(t, home, y, q)),
        }
    }

    /// Nobody reads a text of SQL here: every constant in it may be compared with every column that it names.
    fn text(&mut self, p: &Program, own: &Own) {
        let text = own.text();
        let mut named = BTreeSet::new();
        own_touched(p, own, &mut BTreeSet::new(), &mut named);
        for v in crate::native::constants(&text, own.backslash()) {
            let inside = v.trim_matches('\'');
            if inside.len() >= 10 && inside.as_bytes()[4] == b'-' && inside.as_bytes()[7] == b'-' && inside[..4].parse::<u16>().is_ok() {
                self.days.insert(inside[..10].to_string());
                continue;
            }
            if text.to_lowercase().contains("day") {
                self.apart(v.parse().ok().filter(|n| *n > 0), DAY);
            }
            for c in &named {
                self.values.entry(c.clone()).or_default().insert(v.clone(), true);
            }
        }
    }

    fn program<'a>(&mut self, p: &'a Program) {
        let mut t = Checker::of_parts(p);
        for e in &p.entities {
            if let From::Sql { own, .. } = &e.from {
                self.text(p, own);
            }
            let only = match &e.from {
                From::Source { only, .. } => only.as_ref(),
                From::Pair { only, .. } => Some(only),
                From::Sql { .. } => None,
            };
            for x in e.attrs.iter().map(|a| &a.expr).chain(&e.counts).chain(only).chain(e.links.iter().flat_map(|l| &l.on)) {
                self.row(&mut t, e, x);
            }
            // a partner that is just young enough, and one that is just too old
            for n in e.links.iter().filter(|l| l.as_of.is_some()).filter_map(|l| l.oldest.flatten()).map(i64::from) {
                self.apart(Some(n), DAY);
                self.apart.insert(n * DAY + 1);
            }
        }
        for m in &p.measures {
            self.number(&mut t, p.entity(&m.entity), &m.expr, None);
        }
        for q in p.outputs.iter().map(|o| &o.question) {
            let root = t.root(q).ok().flatten();
            for x in q.items.iter().map(|i| &i.expr).filter(|x| !matches!(&x.e, E::Path(p) if p.last().is_some_and(|n| n == "*"))) {
                match root {
                    Some(r) if q.each.is_some() => self.row(&mut t, r, x),
                    _ => self.number(&mut t, None, x, Some(q)),
                }
            }
            if let Some(h) = &q.having {
                self.number(&mut t, None, h, Some(q));
            }
            if let Some(r) = root {
                q.only.iter().chain(q.by.iter().map(|d| &d.expr)).for_each(|x| self.row(&mut t, r, x));
            }
            if q.by.iter().any(|d| matches!(&d.expr.e, E::Path(n) if n == &["year"] || n == &["quarter"])) {
                self.calendar.insert("year".into());
            }
        }
    }
}

/// `2026-11-01 12:00:00`, so many seconds later.
fn later(moment: &str, by: i64) -> String {
    let n = |r: std::ops::Range<usize>| moment[r].parse::<i64>().unwrap_or(0);
    let s = n(11..13) * 3600 + n(14..16) * 60 + n(17..19) + by;
    let (day, s) = (moved(&moment[..10], s.div_euclid(DAY)), s.rem_euclid(DAY));
    format!("{day} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `2026-11-01` moved by whole days.
pub fn moved(day: &str, by: i64) -> String {
    let n: Vec<i64> = day.split('-').map(|x| x.parse().unwrap_or(1)).collect();
    // days since 1970 and back (Hinnant)
    let (y, m, d) = (if n[1] <= 2 { n[0] - 1 } else { n[0] }, n[1], n[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let z = era * 146_097 + doe + by;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// The sources of one or two programs, with the values worth trying; `broken`: also those that a requirement forbids.
pub fn tables(programs: &[&Program], used: &BTreeSet<String>, broken: bool, d: Db) -> Vec<Table> {
    let mut near = Near::default();
    programs.iter().for_each(|p| near.program(p));
    if broken {
        for p in programs {
            let mut t = Checker::of_parts(p);
            guards(p).iter().for_each(|g| near.row(&mut t, g.e, g.x));
        }
    }
    near.share();
    let days = &near.days;
    // a count of hundreds is out of reach
    let crowd = near.rows.clamp(3, 15);
    let zones: BTreeSet<_> = programs.iter().map(|p| p.zone.clone()).collect();
    // moments around every dated rule; else an ordinary day and one of the next month
    let mut moments: Vec<String> = vec![];
    for d in days {
        // the day itself, the last one before it, and the next one: often of the same month
        moments.extend([format!("{d} 12:00:00"), format!("{} 12:00:00", moved(d, -1)), format!("{} 12:00:00", moved(d, 1))]);
    }
    if let Some(last) = days.last() {
        // and one of another month
        moments.push(format!("{} 12:00:00", moved(last, 32)));
    } else {
        moments.extend(["2026-03-10 12:00:00".into(), "2026-04-02 12:00:00".into(), "2026-03-11 12:00:00".into()]);
    }
    // so far apart that a window or a distance ends between them
    let first = moments[0].clone();
    let mut more: Vec<String> = near.apart.iter().take(24).map(|s| later(&first, *s)).collect();
    more.extend(near.months.iter().map(|n| moved(&first[..10], n * 30 + n / 2) + &first[10..]));
    if near.calendar.contains("hour") {
        more.extend((0..24).map(|h| format!("{} {h:02}:30:00", &first[..10])));
    }
    if near.calendar.contains("weekday") {
        more.extend((1..7).map(|d| moved(&first[..10], d) + &first[10..]));
    }
    if near.calendar.contains("year") {
        // another quarter of this year, and another year
        more.extend([-100, 100].map(|n| moved(&first[..10], n) + &first[10..]));
    }
    for m in more {
        if !moments.contains(&m) {
            moments.push(m);
        }
    }
    // the day all worlds live in is long after; a program that reads the clock gets rows from around it too
    let now = moved(&moments.iter().map(|m| m[..10].to_string()).max().expect("some"), 40);
    if programs.iter().any(|p| reads_clock(p)) {
        moments.extend([format!("{now} 07:00:00"), format!("{} 12:00:00", moved(&now, 1)), format!("{} 12:00:00", moved(&now, -1))]);
        for m in near.apart.iter().filter(|s| **s > 0).take(12).map(|s| later(&format!("{now} 07:00:00"), -s)) {
            if !moments.contains(&m) {
                moments.push(m);
            }
        }
    }
    // late in the evening of one zone it is another day in the next one, and on one evening another month
    let end = moved(&(moved(&(first[..8].to_string() + "01"), 32)[..8].to_string() + "01"), -1);
    if zones.len() > 1 {
        moments.extend((12..24).map(|h| format!("{end} {h}:30:00")).chain((0..12).map(|h| format!("{} {h:02}:30:00", moved(&end, 1)))));
    } else if zones.iter().flatten().any(|z| z != "UTC") {
        moments.extend([&first[..10], &end].map(|d| format!("{d} 23:30:00")));
    }
    let next = |m: &str| m.ends_with("23:30:00");
    let days_of = moments.iter().map(|m| moved(&m[..10], i64::from(next(m)))).collect::<Vec<_>>();
    let mut dates: Vec<String> = vec![];
    for (m, d) in moments.iter().zip(&days_of) {
        for d in [m[..10].to_string(), d.clone()] {
            if !dates.contains(&d) {
                dates.push(d);
            }
        }
    }
    let mut out: Vec<Table> = vec![];
    for name in used {
        let all: Vec<&Source> = programs.iter().filter_map(|p| p.source(name)).collect();
        let Some(s) = all.last() else { continue };
        let entities: Vec<&Entity> = programs.iter().flat_map(|p| &p.entities).filter(|e| matches!(&e.from, From::Source { name: n, .. } if n == name)).collect();
        let versions: BTreeSet<&String> = entities.iter().filter_map(|e| if let From::Source { latest, .. } = &e.from { latest.as_ref() } else { None }).chain(all.iter().filter_map(|s| s.arrives.as_ref())).collect();
        // names that find something else, or that others find
        let ids: BTreeSet<String> = programs
            .iter()
            .flat_map(|p| p.entities.iter().flat_map(|e| e.key.iter().cloned().chain(e.links.iter().flat_map(|l| {
                let mut v = vec![];
                l.on.iter().for_each(|x| paths_of(x, &mut v));
                v.into_iter().filter(|p| p.len() == 1).map(|mut p| p.remove(0))
            }))))
            .collect();
        let mut cells = vec![];
        for c in &s.columns {
            // a word that one source is asked for is worth having wherever a column has this name: they find each other by it
            let words = c.ty == "text";
            let known = near.values.iter().filter(|((s, n), _)| *n == c.name && (words || s == name)).flat_map(|v| v.1).filter(|v| v.0.starts_with('\'') == words);
            let beside: BTreeMap<String, bool> = known.map(|(v, b)| (v.clone(), *b)).collect();
            let mut v: Vec<String> = beside.keys().cloned().collect();
            // what a column holds that has one value in the whole world
            let mut one: Vec<String> = vec![];
            let clock = versions.contains(&c.name);
            // the values that only a crowded world needs
            let mut crowded: Vec<String> = vec![];
            let all_columns = || all.iter().flat_map(|s| &s.columns).filter(|k| k.name == c.name);
            match c.ty.as_str() {
                t if own_type(t) => {
                    let near: Vec<String> = near.values.iter().filter(|((s, n), _)| *n == c.name && s == name).flat_map(|v| v.1.keys().cloned()).collect();
                    v = samples(t, d, &near);
                    one = v.clone();
                }
                "bool" => v = vec!["false".into(), "true".into()],
                "date" => {
                    v = dates.iter().map(|d| format!("DATE '{d}'")).collect();
                    one = days_of.iter().map(|d| format!("DATE '{d}'")).collect();
                }
                "time" => {
                    v = moments.iter().map(|m| format!("TIMESTAMP '{m}'")).collect();
                    one = v.clone();
                }
                "text" => {
                    let lists: Vec<String> = all.iter().flat_map(|s| s.columns.iter().filter(|k| k.name == c.name).filter_map(|k| k.values.as_ref()).flatten().map(|v| format!("'{}'", v.replace('\'', "''")))).collect();
                    if lists.is_empty() {
                        let more: &[&str] = if s.columns.iter().any(|k| k.unit.as_ref().is_some_and(|u| u.over.iter().chain(&u.under).any(|n| *n == c.name))) { &["'USD'", "'GBP'"] } else { &["'A'", "'B'"] };
                        let want = v.len().max(1) + 1;
                        for m in more.iter().filter(|m| !v.contains(&m.to_string())).take(want - v.len()).collect::<Vec<_>>() {
                            v.push(m.to_string());
                        }
                        if crowd > 3 {
                            crowded.extend((0..=crowd).map(|n| format!("'{}'", char::from(b'A' + n as u8))));
                        }
                    } else {
                        v = vec![];
                        for l in lists {
                            if !v.contains(&l) {
                                v.push(l);
                            }
                        }
                        // `or other`: a value that no program names
                        if all_columns().all(|k| k.values.is_none() || k.open) {
                            v.push("'another'".into());
                        }
                    }
                }
                ty => {
                    // a number: around every constant it is compared with
                    let whole = ty == "int";
                    let near: Vec<String> = v
                        .iter()
                        .filter(|n| !whole || n.parse::<i64>().is_ok())
                        .take(8)
                        .flat_map(|n| if beside[n] { vec![(n, true)] } else { vec![(n, false)] })
                        .flat_map(|(n, beside)| {
                            if !beside {
                                return vec![n.clone()];
                            }
                            let x: f64 = n.parse().unwrap_or(0.0);
                            let step = if n.contains('.') { 10f64.powi(-(n.split('.').next_back().map_or(0, str::len) as i32)) } else { 1.0 };
                            vec![n.clone(), number(x + step), number(x - step)]
                        })
                        .collect();
                    let rate = c.unit.as_ref().is_some_and(|u| !u.under.is_empty());
                    // the last one has cents that a product cuts: rounding shows
                    let plain: &[&str] = if ids.contains(&c.name) { &["1", "2"] } else if rate && !whole { &["2", "0.5", "1.17"] } else if c.unit.is_some() && !whole { &["100", "10", "33.33"] } else if whole { &["1", "2", "5"] } else { &["1.5", "10", "33.33"] };
                    if ids.contains(&c.name) && crowd > 3 {
                        crowded.extend((1..=crowd + 1).map(|n| n.to_string()));
                    }
                    v = near.into_iter().chain(plain.iter().map(|s| s.to_string())).collect();
                    let mut seen = BTreeSet::new();
                    v.retain(|x| seen.insert(x.clone()));
                }
            }
            // what one of the programs reads as nothing
            if all_columns().any(|k| k.blank) {
                v.push("''".into());
            }
            if all_columns().any(|k| k.null) {
                v.push("NULL".into());
            }
            let few = v.len();
            crowded.retain(|x| !v.contains(x));
            v.extend(crowded);
            let one = if one.is_empty() { v[..few].to_vec() } else { one };
            cells.push(Cell { name: c.name.clone(), ty: c.ty.clone(), values: v, few, one, clock });
        }
        // the clock itself
        if s.columns.is_empty() {
            continue;
        }
        // without `latest by` the source promises one row per thing
        let plain = entities.iter().find(|e| matches!(&e.from, From::Source { latest: None, only: None, .. }));
        let key = if let Some(e) = plain { e.key.clone() } else if s.key.is_empty() { entities.first().map(|e| e.key.clone()).unwrap_or_default() } else { s.key.clone() };
        out.push(Table { name: name.clone(), cells, key, unique: plain.is_some(), now: now.clone(), rows: crowd });
    }
    out
}

impl Cell {
    /// How a cell is read back from a world. A value of a type of the engine comes back as its place in the list.
    pub fn read(&self, d: Db) -> String {
        if !own_type(&self.ty) {
            return q(&self.name);
        }
        let known: String = self.values.iter().enumerate().skip(1).map(|(n, v)| if v == "NULL" { format!("WHEN {} IS NULL THEN {n} ", q(&self.name)) } else { format!("WHEN {} = {} THEN {n} ", d.as_text(&q(&self.name)), d.as_text(v)) }).collect();
        if known.is_empty() { format!("0 AS {}", q(&self.name)) } else { format!("CASE {known}ELSE 0 END AS {}", q(&self.name)) }
    }

    /// What `read` gave, as a constant again.
    pub fn constant(&self, v: &serde_json::Value) -> String {
        if own_type(&self.ty) {
            return v.as_u64().and_then(|n| self.values.get(n as usize)).unwrap_or(&self.values[0]).clone();
        }
        crate::card::literal(v, self.values.first().map_or("", String::as_str), self.clock)
    }
}

fn number(x: f64) -> String {
    let s = format!("{x:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The day a world lives in.
pub fn present(tables: &[Table]) -> String {
    tables.first().map_or("2026-05-12".into(), |t| t.now.clone())
}

/// Does any definition ask what time it is?
fn reads_clock(p: &Program) -> bool {
    let mut paths = vec![];
    for e in &p.entities {
        let only = match &e.from {
            From::Source { only, .. } => only.as_ref(),
            From::Pair { only, .. } => Some(only),
            From::Sql { .. } => None,
        };
        e.attrs.iter().map(|a| &a.expr).chain(&e.counts).chain(only).for_each(|x| paths_of(x, &mut paths));
    }
    p.measures.iter().map(|m| &m.expr).chain(p.outputs.iter().flat_map(|o| o.question.items.iter().map(|i| &i.expr).chain(&o.question.only))).for_each(|x| paths_of(x, &mut paths));
    paths.iter().any(|p| p == &["now"])
}

/// A type of the engine, or a list: `click.Array(String)`, `text[]`.
pub fn own_type(ty: &str) -> bool {
    ty.contains(['.', '['])
}

/// A type as the engine calls it.
pub fn type_name(ty: &str, d: &dyn Database) -> String {
    match (ty.strip_suffix("[]"), Ty::parse(ty)) {
        (Some(one), _) => d.list_of(&type_name(one, d)),
        (_, Ty::Unknown) => ty.split_once('.').map_or(ty, |o| o.1).to_string(),
        (_, known) => d.type_name(known).to_string(),
    }
}

/// A few values of a type of the engine, as it would read them, the simplest first. `near`: what the program compares
/// them with.
fn samples(ty: &str, d: Db, near: &[String]) -> Vec<String> {
    let full = type_name(ty, d);
    let shown = shown_values(&full, d, near);
    if shown.is_empty() { vec![d.some_value(&full)] } else { shown.into_iter().map(|v| own_value(&v, &full)).collect() }
}

/// A value of a type of the engine, with its type.
pub fn own_value(v: &str, ty: &str) -> String {
    if ty.is_empty() { v.to_string() } else { format!("CAST({v} AS {ty})") }
}

/// `['A', 'B']` for Array(String).
fn shown_values(ty: &str, d: Db, near: &[String]) -> Vec<String> {
    let of = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let quoted = |v: Vec<String>| v.into_iter().map(|v| format!("'{v}'")).collect::<Vec<_>>();
    // those of the program first
    let known = |words: bool, more: Vec<String>| {
        let mut v: Vec<String> = near.iter().filter(|n| n.starts_with('\'') == words && (words || n.parse::<f64>().is_ok())).take(4).cloned().collect();
        v.extend(more.into_iter().filter(|m| !near.contains(m)).collect::<Vec<_>>());
        v
    };
    let list = |v: Vec<String>| {
        let mut out = vec!["[]".to_string()];
        if v.len() > 1 {
            out.extend([format!("[{}]", v[0]), format!("[{}, {}]", v[0], v[1])]);
            out.extend(v[1..v.len().min(5)].iter().map(|v| format!("[{v}]")));
        }
        out
    };
    if let Some(one) = ty.strip_suffix("[]") {
        return list(shown_values(one, d, near));
    }
    let (name, args) = ty.split_once('(').map_or((ty, vec![]), |(n, a)| (n, crate::native::split(a.trim_end().strip_suffix(')').unwrap_or(a), b',').into_iter().map(str::trim).collect()));
    let arg = |i: usize| args.get(i).copied().unwrap_or_default();
    match name.to_lowercase().as_str() {
        "nullable" | "lowcardinality" => shown_values(arg(0), d, near),
        "array" => list(shown_values(arg(0), d, near)),
        "map" => {
            let (k, v) = (shown_values(arg(0), d, near), shown_values(arg(1), d, near));
            let map = |all: &[(usize, usize)]| d.map(&all.iter().map(|(i, j)| (k[*i].clone(), v[*j].clone())).collect::<Vec<_>>());
            let mut out = vec![map(&[])];
            if k.len() > 1 && v.len() > 1 {
                out.extend([map(&[(0, 0)]), map(&[(0, 1), (1, 0)])]);
                // a key of the program with a value of the program
                out.extend((0..k.len().min(4)).flat_map(|i| (0..v.len().min(4)).map(move |j| (i, j))).filter(|(i, j)| i != j && *i < near.len()).take(6).map(|at| map(&[at])));
            }
            out
        }
        "tuple" | "struct" => {
            // a part may have a name before its type
            let part = |a: &&str| a.split_once(' ').filter(|(n, _)| !n.contains('(')).map_or((String::new(), a.to_string()), |(n, t)| (n.trim_matches('"').to_string(), t.trim().to_string()));
            let all: Vec<(String, Vec<String>)> = args.iter().map(part).map(|(n, t)| (n, shown_values(&t, d, near))).collect();
            let one = |i: usize| d.record(&all.iter().map(|(n, v)| (n.clone(), v[i.min(v.len() - 1)].clone())).collect::<Vec<_>>());
            if all.iter().any(|a| a.1.is_empty()) { vec![] } else { vec![one(0), one(1)] }
        }
        "enum" | "enum8" | "enum16" => quoted(args.iter().map(|a| a.split('=').next().unwrap_or_default().trim().trim_matches('\'').to_string()).collect()),
        "string" | "varchar" | "text" => known(true, quoted(of(&["A", "B"]))),
        "fixedstring" => quoted(vec!["A".repeat(arg(0).parse().unwrap_or(1)), "B".repeat(arg(0).parse().unwrap_or(1))]),
        "bool" | "boolean" => of(&["false", "true"]),
        "uuid" => quoted(of(&["00000000-0000-0000-0000-000000000001", "00000000-0000-0000-0000-000000000002"])),
        "ipv4" => quoted(of(&["10.0.0.1", "10.0.0.2"])),
        "ipv6" => quoted(of(&["::1", "::2"])),
        "date" | "date32" => quoted(of(&["2026-03-10", "2026-04-02"])),
        "datetime" | "datetime64" | "timestamp" => quoted(of(&["2026-03-10 12:00:00", "2026-04-02 12:00:00"])),
        "json" => quoted(of(&["{}", "{\"a\":1}"])),
        n if n.starts_with("int") || n.starts_with("uint") || matches!(n, "tinyint" | "smallint" | "bigint" | "hugeint") => known(false, of(&["1", "2", "5"])).into_iter().filter(|v| v.parse::<i64>().is_ok()).collect(),
        n if n.starts_with("float") || n.starts_with("decimal") || n == "double" => known(false, of(&["1.5", "10", "33.33"])),
        _ => vec![],
    }
}

/// `n` random worlds, made inside the engine. Every other one holds at most one row per source: the example a person
/// reads should be as small as that. Where a condition asks for many rows, every fourth one is crowded. A column holds
/// one value in half of the worlds, and columns of one name the same one: else rows would seldom find each other, and
/// many of them would never share a month, a state and a currency.
pub fn random(tables: &[Table], n: usize, seed: u64, d: Db) -> String {
    let now = present(tables);
    let mut s = String::new();
    for t in tables {
        let crowded = t.rows > 3;
        let dice = |of: &str, salt: &str, n: usize| d.dice(of, &format!("{salt}{seed}"), n);
        let group = |c: &Cell| if matches!(c.ty.as_str(), "date" | "time") { "(when)".to_string() } else { c.name.clone() };
        // what is written in the engine's own words is written already
        let nth = |v: &[String], c: &Cell, n: &str| d.nth(&v.iter().map(|v| if own_type(&c.ty) { v.clone() } else { d.constant(v, &c.ty) }).collect::<Vec<_>>(), n);
        // where it stands in its list: the first values are the easiest to read
        let place = |c: &Cell| {
            let own = format!("{}.{}", t.name, c.name);
            let each = dice("w__, r__", &own, c.few);
            let many = if crowded && c.few < c.values.len() { format!("CASE WHEN w__ % 4 = 2 THEN {} ELSE {each} END", dice("w__, r__", &own, c.values.len())) } else { each };
            (format!("{} = 0", dice("w__", &(group(c) + "?"), 2)), dice("w__", &group(c), c.one.len()), many)
        };
        let mut cols = vec!["w__".to_string(), "r__".into()];
        let mut cost = vec!["100".to_string()];
        for (n, c) in t.cells.iter().enumerate() {
            if c.clock {
                // what was changed last did not always arrive last
                let later = t.cells[..n].iter().any(|c| c.clock);
                let minute = if later { "(CASE WHEN w__ % 8 IN (2, 3) THEN 3 - r__ ELSE r__ END)" } else { "r__" };
                cols.push(format!("{} AS {}", d.minutes_after(&d.moment(&format!("{} {:02}:00:00", moved(&now, -20), 8), 3), minute), q(&c.name)));
                continue;
            }
            let (same, one, many) = place(c);
            cols.push(format!("CASE WHEN {same} THEN {} ELSE {} END AS {}", nth(&c.one, c, &one), nth(&c.values, c, &many), q(&c.name)));
            cost.push(format!("CASE WHEN {same} THEN {one} ELSE {many} END"));
        }
        cols.push(format!("{} AS cost__", cost.join(" + ")));
        let many = dice("w__", &t.name, 5);
        let top = t.rows as usize;
        let grid = format!("{} AS a CROSS JOIN {} AS b", d.numbers("w__", n), d.numbers("r__", top));
        let many_rows = if crowded { format!("WHEN w__ % 4 = 2 THEN {top} - {many} % 2 ") } else { String::new() };
        let some = |n: [usize; 5]| d.nth(&n.map(|n| n.to_string()), &many);
        let rows = format!("SELECT {}\nFROM {grid}\nWHERE r__ < CASE {many_rows}WHEN w__ % 2 = 0 THEN {} ELSE {} END", cols.join(",\n  "), some([0, 1, 1, 2, 3]), some([0, 0, 1, 1, 1]));
        let rows = if t.unique { d.one_of_each(&rows, &format!("w__, {}", t.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ")), "r__", false) } else { rows };
        s += &format!("{}\n{rows};\n", d.temp(&world_name(&t.name)));
    }
    s
}

/// Worlds with given rows: `(world, column -> value)` per table. Written so that thousands of rows are read at once.
pub fn given(tables: &[Table], rows: &BTreeMap<String, Vec<(usize, BTreeMap<String, String>)>>, d: Db) -> String {
    let now = present(tables);
    let filled = |t: &Table| -> Vec<(usize, Vec<String>)> {
        let value = |c: &Cell, r: usize, row: &BTreeMap<String, String>| row.get(&c.name).cloned().unwrap_or_else(|| if c.clock { format!("TIMESTAMP '{} 08:{:02}:00'", moved(&now, -20), r % 60) } else { c.values[0].clone() });
        rows.get(&t.name).into_iter().flatten().enumerate().map(|(r, (w, row))| (*w, t.cells.iter().map(|c| value(c, r, row)).collect())).collect()
    };
    tables.iter().map(|t| d.given(&world_name(&t.name), &t.cells, &filled(t), &now)).collect()
}

/// `2026-12-24 08:00:00`, in UTC.
pub fn this_moment() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    format!("{} {:02}:{:02}:{:02}", moved("1970-01-01", s / 86_400), s / 3600 % 24, s / 60 % 60, s % 60)
}

/// The present time of all worlds. Where two programs look at two clocks the second one is a day ahead, or nobody would see it.
pub fn clock(programs: &[&Program], tables: &[Table], d: Db) -> String {
    let mut seen: Vec<(&str, &str)> = vec![];
    let mut all: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (t, c) in programs.iter().map(|p| p.clock.as_ref().map_or(("now", "now"), |(t, c)| (t, c))) {
        if !seen.contains(&(t, c)) {
            let time = d.moment(&format!("{} 08:00:00", moved(&present(tables), seen.len() as i64)), 3);
            all.entry(t).or_default().push(format!("{time} AS {}", q(c)));
            seen.push((t, c));
        }
    }
    all.into_iter().map(|(t, cols)| format!("{} SELECT {};\n", d.temp(&world_name(t)), cols.join(", "))).collect()
}

/// What must be true for every row of a thing, or nothing is published: a partner that has to be there, a requirement.
pub struct Guard<'a> {
    pub e: &'a Entity,
    pub x: &'a X,
    /// what the reader of the alarm is told
    pub words: String,
}

pub fn guards(p: &Program) -> Vec<Guard<'_>> {
    let mut out = vec![];
    for e in &p.entities {
        for l in e.links.iter().filter(|l| l.absent == Absent::Never && !matches!(&e.from, From::Pair { a, b, .. } if l.name == *a || l.name == *b)) {
            let Some(to) = p.entity(&l.to) else { continue };
            let x = X { e: E::IsNull(Box::new(at(e.span, &[&l.name, &to.key[0]])), true), span: e.span };
            out.push(Guard { e, x: kept(x), words: format!("a `{}` without its `{}`", e.name, l.name) });
        }
        for (x, words) in &e.requires {
            out.push(Guard { e, x, words: words.clone().unwrap_or_else(|| format!("a `{}` that breaks `require {}`", e.name, crate::show::show(x))) });
        }
    }
    out
}

/// The worlds in which this guard stops everything.
pub fn stops(g: &Gen, guard: &Guard) -> crate::fault::Result<String> {
    Ok(format!("SELECT w__ FROM (\n{}\n) AS r WHERE NOT coalesce(fine, false)", g.rows(g.entity(&guard.e.name), &[("fine".to_string(), guard.x.clone())], None)?))
}

/// What this stage has no rows for: by the names of their tables.
fn absent(g: &Gen, all: &[Table]) -> BTreeSet<String> {
    let mut names: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
    if let Some((clock, _)) = &g.p.clock {
        names.push(clock);
    }
    g.p.sources.iter().filter(|s| !names.contains(&s.name.as_str())).map(|s| world_name(&s.name)).chain(g.p.entities.iter().filter_map(|e| match &e.from {
        From::Sql { own, .. } if untried_text(e).is_some() || !inside(g.p, own).0.iter().all(|s| names.contains(&s.as_str())) => Some(foreign_name(&g.own_meaning(own))),
        _ => None,
    })).collect()
}

/// Worlds with a value that a description rules out: a run stops there before it computes anything.
pub fn ruled_out(g: &Gen, all: &[Table]) -> Vec<String> {
    let mut out = vec![];
    let broken = |c: &Column| {
        let (n, text) = (q(&c.name), c.ty == "text");
        let known = c.values.as_ref().filter(|_| !c.open).map(|v| v.iter().chain(c.blank.then_some(&String::new())).map(|v| g.d.text(v)).collect::<Vec<_>>().join(", "));
        [(!c.null).then(|| format!("{n} IS NULL")), (text && !c.blank).then(|| format!("{n} = ''")), known.map(|k| format!("{n} NOT IN ({k})"))]
    };
    for (t, s) in all.iter().filter_map(|t| g.p.source(&t.name).map(|s| (t, s))) {
        let any: Vec<String> = s.columns.iter().filter(|c| t.cells.iter().any(|k| k.name == c.name && k.ty == c.ty)).flat_map(broken).flatten().collect();
        out.push(format!("SELECT w__ FROM {} WHERE {}", world_name(&t.name), if any.is_empty() { "false".into() } else { any.join(" OR ") }));
    }
    let absent = absent(g, all);
    for e in &g.p.entities {
        let From::Sql { own, columns, .. } = &e.from else { continue };
        let table = foreign_name(&g.own_meaning(own));
        if absent.contains(&table) {
            continue;
        }
        let any: Vec<String> = columns.iter().flat_map(broken).flatten().collect();
        let key = e.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ");
        out.extend((!any.is_empty()).then(|| format!("SELECT w__ FROM {table} WHERE {}", any.join(" OR "))));
        out.push(format!("SELECT w__ FROM {table} GROUP BY w__, {key} HAVING count(*) > 1"));
    }
    out
}

/// Worlds that the program would refuse to publish, each with the words for it.
pub fn refused(g: &Gen, all: &[Table]) -> Vec<(String, String)> {
    let mut out = vec![];
    let absent = absent(g, all);
    let staged = |sql: &str| !crate::native::names(sql, g.d.about().backslash).iter().any(|n| absent.contains(&n.name));
    for guard in guards(g.p).into_iter().filter(|r| !r.x.moody()) {
        if let Ok(sql) = stops(g, &guard)
            && staged(&sql)
        {
            out.push((guard.words, sql));
        }
    }
    out
}

pub fn sources_of(p: &Program, touched: &BTreeSet<(String, String)>) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = touched.iter().map(|t| t.0.clone()).collect();
    if let Some((t, _)) = &p.clock {
        out.remove(t);
    }
    out
}
