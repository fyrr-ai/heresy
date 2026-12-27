//! What a value means: its type, its unit, whose rows own it, and when it may be missing.
//! Everything a report could get wrong silently is refused here, with the reason and the way out.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::db::{ALL, Fun, named};
use crate::fault::{Fault, Result};
use crate::lex::Span;
use crate::show::canon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Dec,
    Float,
    Text,
    Bool,
    Date,
    Time,
    Null,
    /// a function of the engine that this compiler does not know
    Unknown,
}

impl Ty {
    pub fn parse(s: &str) -> Ty {
        match s {
            "int" => Ty::Int,
            "decimal" => Ty::Dec,
            "float" => Ty::Float,
            "text" => Ty::Text,
            "bool" => Ty::Bool,
            "date" => Ty::Date,
            "time" => Ty::Time,
            _ => Ty::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Ty::Int => "int",
            Ty::Dec => "decimal",
            Ty::Float => "float",
            Ty::Text => "text",
            Ty::Bool => "bool",
            Ty::Date => "date",
            Ty::Time => "time",
            Ty::Null => "null",
            Ty::Unknown => "unknown",
        }
    }
    fn number(self) -> bool {
        matches!(self, Ty::Int | Ty::Dec | Ty::Float | Ty::Unknown | Ty::Null)
    }
}

/// `EUR` is a fixed unit; `@order.currency` is "whatever this column says".
pub type Unit = BTreeMap<String, i32>;

#[derive(Clone, Debug, PartialEq)]
pub enum Sum {
    /// a constant or a flag: adds up for whoever counts it
    Free,
    /// adds up over the rows of these entities (exactly one is right)
    Flow(BTreeSet<String>),
    /// a level at a point in time: adds up over everything but that time
    Level(String, String),
    /// a price, a rate, a ratio: never adds up
    Rate(&'static str),
}

/// `1 / quantity`: an amount times this is a ratio, only written in another way.
const ONE_OVER: &str = "one over an amount";

/// The words for functions that this language does not have, but has something for.
fn no_function(span: Span, name: &str) -> Fault {
    let f = Fault::new(span, format!("there is no function `{name}`"));
    match name.to_lowercase().as_str() {
        "coalesce" | "ifnull" | "nvl" | "isnull" => f.fix("what stands for a missing value: `a else b`"),
        "nullif" => f.fix("`case when a != b then a end`"),
        "if" | "iff" | "iif" | "multiif" | "decode" => f.fix("`case when ... then ... else ... end`"),
        "date_trunc" | "tostartofmonth" | "tostartofweek" | "todate" | "tomonday" => f.fix("the day, week, month, quarter or year of a moment: `month(x)`"),
        "cast" | "try_cast" => f.fix("`int(x)`, `float(x)`, `text(x)`, `date(x)`"),
        "next" | "previous" | "rank" | "row" | "lead" | "lag" | "row_number" | "dense_rank" => f.fix("a place among siblings says who they are and by what: `next(x) per customer_id by ordered_at`; also `previous`, `rank`, `row`"),
        _ => f.fix(format!("a function of one engine is called with the name of the engine: {}", ALL.iter().map(|d| format!("`{}.{name}(...)`", d.about().word)).collect::<Vec<_>>().join(" or "))),
    }
}

fn is_function(name: &str) -> bool {
    name.contains('.') || matches!(name, "day" | "week" | "month" | "quarter" | "year") || Fun::named(name).is_some()
}

/// 30 `[EUR/invoice]`, seen from one `invoice`, are 30 EUR of that invoice.
fn of_one(mut i: Info, e: &Entity) -> Info {
    if i.sum == Sum::Rate(PER_UNIT) && i.unit.get(&e.name) == Some(&-1) && i.unit.iter().all(|(n, k)| *k > 0 || *n == e.name) {
        i.unit.remove(&e.name);
        i.sum = Sum::Flow(BTreeSet::from([e.name.clone()]));
    }
    i
}

const PER_UNIT: &str = "a value per unit";

/// The 7 of order 7: it finds the order and is no amount of anything.
const A_NAME: &str = "a part of the key";

#[derive(Clone, Debug)]
pub struct Info {
    pub ty: Ty,
    pub unit: Unit,
    pub sum: Sum,
    /// links whose absence leaves this value empty
    pub gaps: BTreeSet<(String, Absent)>,
    /// how many rounds of "all siblings must be known first" are below this value
    pub level: usize,
    /// reads the present time
    pub clock: bool,
    /// asks the engine for something that can be another thing tomorrow: `click.dictGet(...)`
    pub moody: bool,
    /// a number over many rows: the links it waits for, which leave rows out of it. None: not such a number, or `complete`
    pub left_out: Option<BTreeSet<String>>,
}

impl Info {
    fn plain(ty: Ty) -> Info {
        Info { ty, unit: Unit::new(), sum: Sum::Free, gaps: BTreeSet::new(), level: 0, clock: false, moody: false, left_out: None }
    }
    fn with(mut self, others: &[&Info]) -> Info {
        for o in others {
            self.gaps.extend(o.gaps.iter().cloned());
            self.level = self.level.max(o.level);
            self.clock |= o.clock;
            self.moody |= o.moody;
        }
        self
    }
}

pub fn unit_name(u: &Unit) -> String {
    let one = |n: &String, k: i32| {
        let n = n.strip_prefix('@').map_or(n.clone(), |c| format!("the currency in {c}"));
        if k > 1 { format!("{n}^{k}") } else { n }
    };
    let over: Vec<_> = u.iter().filter(|(_, k)| **k > 0).map(|(n, k)| one(n, *k)).collect();
    let under: Vec<_> = u.iter().filter(|(_, k)| **k < 0).map(|(n, k)| one(n, -*k)).collect();
    match (over.is_empty(), under.is_empty()) {
        (true, true) => "no unit".into(),
        (false, true) => over.join(" * "),
        (true, false) => format!("1 / {}", under.join(" / ")),
        _ => format!("{} / {}", over.join(" * "), under.join(" / ")),
    }
}

pub struct Checker<'a> {
    pub p: &'a Program,
    /// attributes being typed right now, to find circles
    open: Vec<(String, String)>,
    cache: BTreeMap<(String, String), Info>,
    /// inside `complete(...)`: nothing waits there, so every number counts all its rows
    complete: bool,
    /// things of which it is known that what counts does not hang on itself
    counted: BTreeSet<String>,
    /// things written as SQL that do not read themselves
    known: BTreeSet<String>,
    /// what is surely there where the expression that is typed right now is asked at all
    there: BTreeSet<(String, Absent)>,
    /// asked only for the types of parts of a program that is known to be right: what stood around them is not known here
    parts: bool,
    /// values that are gone because one of their parts is missing: the thing, the part, and what the strict rules say about it
    pub torn: Vec<(String, (String, Absent), Fault)>,
}

/// A compiler run is short: a part made on the way lives until its end.
pub fn kept<T>(x: T) -> &'static T {
    Box::leak(Box::new(x))
}

/// What a name inside an entity stands for.
pub enum Found<'a> {
    Column(&'a Column),
    Attr(&'a Attr),
    Link(&'a Link),
}

/// Of two columns with one name only one can be shown, and nobody would be told that the other is gone.
fn described_once(columns: &[Column]) -> Result<()> {
    let mut seen = BTreeSet::new();
    match columns.iter().find(|c| !seen.insert(&c.name)) {
        Some(c) => Err(Fault::new(c.span, format!("column `{}` is described twice", c.name)).rule("one-definition").fix("give one of them another name where it is made")),
        None => Ok(()),
    }
}

/// `or null means 0` is a value like the others.
fn fits_its_column(c: &Column) -> Result<()> {
    let Some(Means::Value(x)) = &c.means else { return Ok(()) };
    let ty = match &x.e {
        E::Text(_) => "text",
        E::Date(_) => "date",
        E::Bool(_) => "bool",
        _ => "number",
    };
    let fits = match c.ty.as_str() {
        "int" | "decimal" | "float" => ty == "number",
        "time" => ty == "date",
        t => ty == t,
    };
    if !fits {
        return Err(Fault::new(x.span, format!("{} is no {}: `{}` cannot be read as it", crate::show::show(x), c.ty, c.name)).rule("missing"));
    }
    if let (E::Text(t), Some(all), false) = (&x.e, &c.values, c.open)
        && !all.contains(t)
    {
        return Err(Fault::new(x.span, format!("'{t}' is not one of the values of this column: {}", all.join(", "))).rule("closed-list").fix("add it to the list"));
    }
    Ok(())
}

/// The same for what a table shows. A name behind a star is meant to take the place of a column of the star.
fn two_names(o: &Output) -> Result<()> {
    let mut seen = BTreeSet::new();
    let stars = |x: &X| matches!(&x.e, E::Path(p) if p.last().is_some_and(|n| n == "*")) || matches!(&x.e, E::Else(a, _) if matches!(&a.e, E::Path(p) if p.last().is_some_and(|n| n == "*")));
    for (n, i) in o.question.by.iter().enumerate().chain(o.question.items.iter().enumerate()).filter(|(_, i)| !stars(&i.expr)) {
        let name = i.name.clone().unwrap_or_else(|| crate::sql::said(&i.expr, n));
        if !seen.insert(name.to_lowercase()) {
            return Err(Fault::new(i.expr.span, format!("`{}` would have two columns `{name}`", o.name)).rule("one-definition").why("only one of them could be shown, and nobody would see that the other is gone").fix("name one of them: `... as another_name`"));
        }
    }
    Ok(())
}

pub fn columns<'a>(p: &'a Program, e: &'a Entity) -> Vec<&'a Column> {
    match &e.from {
        From::Source { name, .. } => p.source(name).map(|s| s.columns.iter().collect()).unwrap_or_default(),
        From::Sql { columns, .. } => columns.iter().collect(),
        // a pair has the keys of both sides; everything else is reached through them
        From::Pair { a, b, .. } => {
            let mut out: Vec<&'a Column> = vec![];
            for side in [a, b] {
                if side == "day" {
                    out.push(kept(Column { name: "day".into(), ty: "date".into(), optional: false, null: false, blank: false, unit: None, level_at: None, values: None, open: false, role: Role::Plain, means: None, span: e.span }));
                } else if let Some(s) = p.entity(side) {
                    for k in &s.key {
                        if !out.iter().any(|c| c.name == *k)
                            && let Some(Found::Column(c)) = find(p, s, k)
                        {
                            out.push(c);
                        }
                    }
                }
            }
            out
        }
    }
}

/// A dated rule asks the time of its row.
fn dated(x: &X, time: &str) -> X {
    let mut y = map_paths(x, &|p| p.to_vec());
    fn go(x: &mut X, time: &str) {
        match &mut x.e {
            E::Until(a, _, b, t) => {
                go(a, time);
                go(b, time);
                if matches!(t.e, E::Null) {
                    **t = X::path(&[time], x.span);
                }
            }
            E::Not(a) | E::Neg(a) | E::IsNull(a, _) => go(a, time),
            E::Bin(_, a, b) | E::Else(a, b) => {
                go(a, time);
                go(b, time);
            }
            _ => (),
        }
    }
    go(&mut y, time);
    y
}

/// `order.money split by value` says: this row's part of an amount of its whole. The third argument is the arithmetic.
fn split(x: &X, e: &Entity, p: &Program) -> Result<X> {
    let mut out = x.clone();
    fn go(x: &mut X, e: &Entity, p: &Program) -> Result<()> {
        let span = x.span;
        match &mut x.e {
            E::Call(c) if c.name == "split" && c.args.len() == 2 => {
                let (a, b) = (c.args[0].clone(), c.args[1].clone());
                let l = first_name(&a).and_then(|n| e.link(&n)).ok_or_else(|| {
                    Fault::new(a.span, "only an amount of the whole can be split among its rows").rule("split").fix(format!("name the link first, for example `{}`", e.links.first().map_or("order.amount split by quantity".into(), |l| format!("{}.amount split by quantity", l.name))))
                })?;
                let keys: Vec<X> = if l.on.is_empty() { p.entity(&l.to).map(|t| t.key.iter().map(|k| X::path(&[k], span)).collect()).unwrap_or_default() } else { l.on.clone() };
                let at = |e: E| X { e, span };
                let bx = |x: X| Box::new(x);
                let per = |name: &str, args: Vec<X>| at(E::Call(Box::new(Call { name: name.into(), args, per: Some((keys.clone(), vec![])), ..Call::default() })));
                let all = per("sum", vec![b.clone()]);
                let share = at(E::Bin("*", bx(a.clone()), bx(at(E::Bin("/", bx(b.clone()), bx(all.clone()))))));
                let even = at(E::Bin("/", bx(a.clone()), bx(per("count", vec![]))));
                c.args.push(at(E::Case(vec![(at(E::Bin("!=", bx(all), bx(at(E::Num("0".into()))))), share)], Some(bx(even)))));
                Ok(())
            }
            E::Call(c) => c.args.iter_mut().chain(&mut c.filter).try_for_each(|a| go(a, e, p)),
            E::Not(a) | E::Neg(a) | E::IsNull(a, _) => go(a, e, p),
            E::Bin(_, a, b) | E::Else(a, b) | E::Like(a, b, _) => go(a, e, p).and_then(|()| go(b, e, p)),
            E::Until(a, _, b, _) => go(a, e, p).and_then(|()| go(b, e, p)),
            E::Between(a, b, c) => go(a, e, p).and_then(|()| go(b, e, p)).and_then(|()| go(c, e, p)),
            E::In(a, l, ..) => go(a, e, p).and_then(|()| l.iter_mut().try_for_each(|x| go(x, e, p))),
            E::Case(w, o) => {
                for (c, v) in w {
                    go(c, e, p)?;
                    go(v, e, p)?;
                }
                o.as_mut().map_or(Ok(()), |o| go(o, e, p))
            }
            _ => Ok(()),
        }
    }
    go(&mut out, e, p)?;
    Ok(out)
}

/// After reading all files: a pair gets the keys of its sides and a link to each of them.
pub fn finish(p: &mut Program) -> Result<()> {
    objects(p)?;
    for i in 0..p.outputs.len() {
        // `when place <= 3`: the name of an item stands for the item
        let q = &p.outputs[i].question;
        if let Some(h) = &q.having {
            // by the name it has in the table, or by the one it was asked with
            let groups: Vec<(String, String)> = q.by.iter().enumerate().map(|(i, d)| (crate::sql::said(&d.expr, i), d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, i)))).collect();
            let new = place_paths(h, &mut |path| {
                // `when country != 'unknown'`: a name after `by`, marked by an empty first word
                if path.len() == 1
                    && p.measure(&path[0]).is_none()
                    && let Some(g) = groups.iter().find(|g| g.1 == path[0]).or(groups.iter().find(|g| g.0 == path[0]))
                {
                    return X { e: E::Path(vec![String::new(), g.1.clone()]), span: h.span };
                }
                let item = q.items.iter().find(|i| path.len() == 1 && i.name.as_ref() == Some(&path[0]) && p.measure(&path[0]).is_none());
                item.map_or(X { e: E::Path(path.to_vec()), span: h.span }, |i| i.expr.clone())
            });
            p.outputs[i].question.having = Some(new);
        }
    }
    for e in &mut p.entities {
        if let Some(t) = &e.time {
            e.counts = e.counts.as_ref().map(|c| dated(c, t));
            for a in &mut e.attrs {
                a.expr = dated(&a.expr, t);
            }
        }
    }
    for i in 0..p.entities.len() {
        let From::Pair { a, b, .. } = p.entities[i].from.clone() else { continue };
        let span = p.entities[i].span;
        let mut key: Vec<String> = vec![];
        let mut links = vec![];
        for side in [&a, &b] {
            if side == "day" {
                key.push("day".into());
                continue;
            }
            let s = p.entity(side).ok_or_else(|| Fault::new(span, format!("there is no `each {side}`")))?;
            if matches!(s.from, From::Pair { .. }) && s.key.is_empty() {
                return Err(Fault::new(span, format!("`{side}` is a pair that is described later")).fix("put it before this one"));
            }
            for k in &s.key {
                if !key.contains(k) {
                    key.push(k.clone());
                }
            }
            links.push(Link { name: side.clone(), to: side.clone(), on: vec![], absent: Absent::Never, whole: false, as_of: None, oldest: None, patience: None, span });
        }
        let e = &mut p.entities[i];
        e.key = key;
        links.append(&mut e.links);
        e.links = links;
        if e.time.is_none() && b == "day" {
            e.time = Some("day".into());
        }
    }
    // `as of day`: the last part of the partner's key is a time, the rest finds it
    let before = p.clone();
    for e in &mut p.entities {
        for l in e.links.iter_mut().filter(|l| l.as_of.is_some() && l.on.is_empty()) {
            if let Some(to) = before.entity(&l.to) {
                l.on = to.key.iter().take(to.key.len().saturating_sub(1)).map(|k| X::path(&[k], l.span)).collect();
            }
        }
    }
    let before = p.clone();
    for e in &mut p.entities {
        let old = before.entity(&e.name).expect("the same").clone();
        for a in &mut e.attrs {
            a.expr = split(&a.expr, &old, &before)?;
        }
    }
    for m in &mut p.measures {
        if let Some(e) = before.entity(&m.entity) {
            m.expr = split(&m.expr, e, &before)?;
        }
    }
    let before = p.clone();
    for e in &mut p.entities {
        if let From::Sql { own, .. } = &mut e.from {
            *own = resolved(&before, own)?;
            early(&before, &own.objects, own.span)?;
        }
    }
    partners(p);
    // `or skip` is a condition that nobody has to write
    for i in 0..p.entities.len() {
        for l in p.entities[i].links.clone().iter().filter(|l| l.absent == Absent::Skip) {
            let Some(k) = p.entity(&l.to).and_then(|t| t.key.first().cloned()) else { continue };
            let here = X { span: l.span, e: E::IsNull(Box::new(X::path(&[&l.name, &k], l.span)), true) };
            let e = &mut p.entities[i];
            e.counts = Some(match e.counts.take() {
                Some(c) => X { span: l.span, e: E::Bin("and", Box::new(c), Box::new(here)) },
                None => here,
            });
        }
    }
    claims(p)
}

/// `customer is null`: a partner is there when its key is.
fn partners(p: &mut Program) {
    fn go(x: &mut X, key: &dyn Fn(&[String]) -> Option<String>) {
        if let E::IsNull(a, _) = &mut x.e
            && let E::Path(path) = &mut a.e
            && let Some(k) = key(path)
        {
            path.push(k);
        }
        x.parts_mut().into_iter().for_each(|y| go(y, key));
    }
    let before = p.clone();
    let key = |e: &Entity, path: &[String]| {
        // `max(line.price) where line.product is not null`: it begins with the rows of another thing
        let (mut here, mut rest) = match path {
            [first, _, ..] if find(&before, e, first).is_none() => (before.entity(first)?, &path[1..]),
            _ => (e, path),
        };
        while let Some(Found::Link(l)) = way(&before, here, rest) {
            (here, rest) = (before.entity(&l.to)?, &rest[1..]);
            if rest.is_empty() {
                return here.key.first().cloned();
            }
        }
        None
    };
    for (e, new) in before.entities.iter().zip(&mut p.entities) {
        new.expressions().into_iter().for_each(|x| go(x, &|path| key(e, path)));
    }
    for m in &mut p.measures {
        let home = before.entity(&m.entity);
        go(&mut m.expr, &|path| home.and_then(|e| key(e, path)));
    }
    for q in p.outputs.iter_mut().map(|o| &mut o.question).chain(p.claims.iter_mut().map(|c| &mut c.question)) {
        // the thing whose rows are listed, or those that are counted
        let mut homes: Vec<&Entity> = q.each.iter().filter_map(|n| before.entity(n)).collect();
        if homes.is_empty() {
            let mut names = vec![];
            q.items.iter().for_each(|i| crate::sql::paths_of(&i.expr, &mut names));
            homes = before.measures.iter().filter(|m| names.iter().any(|n| n.len() == 1 && n[0] == m.name)).filter_map(|m| before.entity(&m.entity)).collect();
        }
        q.expressions().into_iter().for_each(|x| go(x, &|path| homes.iter().find_map(|e| key(e, path))));
    }
}

/// A rule about numbers judges a group when it is complete and old enough: `complete` where something waits, and the last day behind each side.
fn claims(p: &mut Program) -> Result<()> {
    let before = p.clone();
    let mut c = Checker::of_parts(kept(before));
    for i in 0..p.claims.len() {
        let q = &c.p.claims[i].question;
        for (n, item) in q.items.iter().enumerate() {
            let mut links = BTreeSet::new();
            if c.waits_for(&item.expr, None, &mut links).is_ok() && !links.is_empty() {
                p.claims[i].question.items[n].expr = X { span: item.expr.span, e: E::Call(Box::new(Call { name: "complete".into(), args: vec![item.expr.clone()], ..Call::default() })) };
            }
        }
        let (after, span) = (p.claims[i].after, p.claims[i].span);
        let taken: Vec<String> = c.p.measures.iter().map(|m| m.name.clone()).chain(q.by.iter().enumerate().map(|(i, d)| d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, i)))).collect();
        for home in if after > 0 { c.all_homes(q) } else { vec![] } {
            let Some(e) = c.p.entity(&home) else { continue };
            let time = c.time_of(e, span).ok_or_else(|| {
                Fault::new(span, format!("`after {after} days`: since when? `{home}` has no day")).rule("day").fix(format!("say which of its times is the day it belongs to: `time ...` in `each {home}`"))
            })?;
            let day = if c.value(kept(time.clone()), e).is_ok_and(|i| i.ty == Ty::Time) { X { span, e: E::Call(Box::new(Call { name: "day".into(), args: vec![time], ..Call::default() })) } } else { time };
            let name = crate::sql::ours(&format!("last__{home}"), taken.iter());
            if p.measure(&name).is_none() {
                p.measures.push(Measure { name: name.clone(), entity: home, ty: None, expr: X { span, e: E::Call(Box::new(Call { name: "max".into(), args: vec![day], ..Call::default() })) }, unit: None, made: true, span });
            }
            p.claims[i].question.items.push(Named { expr: X::path(&[&name], span), name: Some(name) });
        }
    }
    Ok(())
}

/// Every call in it that asks for more than the group of its row.
fn of_others<'x>(x: &'x X, out: &mut Vec<(&'x X, &'x Call)>) {
    if let E::Call(c) = &x.e
        && c.of_groups()
    {
        out.push((x, c));
    }
    x.parts().into_iter().for_each(|p| of_others(p, out));
}

/// Does this name stand somewhere in the text, in quotes or not? `SOURCE(CLICKHOUSE(TABLE 'rates' DB 'raw'))` speaks of raw.rates.
fn mentions(text: &str, name: &str) -> bool {
    let bare = crate::native::without_quotes(name);
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let stands = |n: &str| text.match_indices(n).any(|(i, _)| !part(text[..i].chars().next_back()) && !part(text[i + n.len()..].chars().next()));
    stands(name) || stands(&bare) || bare.split_once('.').is_some_and(|(db, table)| {
        let low = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        low.contains(&format!("table '{}'", table.to_lowercase())) && low.contains(&format!("db '{}'", db.to_lowercase()))
    })
}

/// What reads an object is made after it.
fn early(p: &Program, objects: &[String], span: Span) -> Result<()> {
    let Some(o) = objects.iter().filter_map(|n| p.object(n)).find(|o| o.late) else { return Ok(()) };
    let table = o.reads.iter().find(|r| p.outputs.iter().any(|t| t.name == **r)).unwrap_or(&o.name);
    Err(Fault::new(span, format!("`{}` is made of `{table}`, so it is made after all tables, and here one needs it before", o.name))
        .rule("order")
        .why("what reads it would always be one run behind")
        .fix(format!("read `{{{table}}}` itself, in `from click\"\"\"...\"\"\"`"))
        .fix(format!("let `{}` read sources only", o.name)))
}

/// What the objects of an engine read: every name of this program in their texts, and what their author says.
fn objects(p: &mut Program) -> Result<()> {
    if p.objects.is_empty() {
        return Ok(());
    }
    let before = p.clone();
    for i in 0..p.objects.len() {
        let o = &before.objects[i];
        let fault = |span: Span, what: String| Err(Fault::new(span, what).rule("order"));
        if let Some(hole) = o.own.pieces.iter().chain(o.then.iter().flat_map(|t| &t.pieces)).any(|x| !matches!(x, Piece::Text(_))).then_some(o.own.span) {
            return Err(Fault::new(hole, "no `{ }` here: an object of the engine lives outside of a run").fix("write the names of tables"));
        }
        if before.source(&o.name).is_some() || before.outputs.iter().any(|t| t.name == o.name) {
            return Err(Fault::new(o.span, format!("there is a table `{}` already", o.name)).rule("one-definition"));
        }
        let text = o.own.text();
        let names: Vec<&String> = before.sources.iter().map(|s| &s.name).chain(before.outputs.iter().filter(|t| t.stored()).map(|t| &t.name)).chain(before.objects.iter().map(|x| &x.name)).filter(|n| **n != o.name).collect();
        let mut reads: Vec<String> = names.iter().filter(|n| mentions(&text, n)).map(|n| n.to_string()).collect();
        for (f, span) in &o.follows {
            if !names.contains(&f) {
                let fault = Fault::new(*span, format!("there is no source, table or object `{f}`"));
                return Err(match nearest(f, names.iter().copied()) {
                    Some(m) => fault.fix(format!("did you mean `{m}`?")),
                    None => fault,
                });
            }
            if !reads.contains(f) {
                reads.push(f.clone());
            }
        }
        if let Some(later) = reads.iter().find(|r| before.objects[i..].iter().any(|x| x.name == **r)) {
            return fault(o.span, format!("`{}` reads `{later}`, which is made after it", o.name)).map_err(|f| f.fix(format!("write `object {later}` above it")));
        }
        let first = o.first_words();
        if first.starts_with("CREATE ") && !first.starts_with("CREATE OR REPLACE ") && !o.stays() {
            return Err(Fault::new(o.span, format!("the text that makes `{}` can run only once", o.name))
                .rule("stored")
                .why("the next script that makes all objects would stop here")
                .fix("it may be made again and again: `CREATE OR REPLACE ...`")
                .fix("it stays as it is once it is there: `CREATE ... IF NOT EXISTS ...`"));
        }
        if let (Some(from), None, true) = (reads.first(), &o.then, o.copies()) {
            return Err(Fault::new(o.span, format!("`{}` is a copy of {from}, and nobody brings new rows into it", o.name))
                .rule("stored")
                .why("whatever reads it would show the rows of the day on which it was made, and look up to date")
                .fix(format!("say what has to run when {from} has changed: `then {}\"\"\"...\"\"\"`", o.own.engine))
                .fix("let the engine do it: a view, or a dictionary with a `LIFETIME`"));
        }
        let late = reads.iter().any(|r| before.outputs.iter().any(|t| t.name == *r) || p.objects[..i].iter().any(|x| x.name == *r && x.late));
        p.objects[i].reads = reads;
        p.objects[i].late = late;
    }
    // where a value asks one of them
    fn mark(x: &mut X, p: &Program) -> Result<()> {
        let span = x.span;
        if let E::Call(c) = &mut x.e
            && c.name.contains('.')
        {
            let said: String = c.text.iter().cloned().chain(c.args.iter().filter_map(|a| if let E::Text(t) = &a.e { Some(format!("'{t}'")) } else { None })).collect::<Vec<_>>().join(" ");
            c.objects = p.objects.iter().filter(|o| mentions(&said, &o.name)).map(|o| o.name.clone()).collect();
            early(p, &c.objects, span)?;
        }
        x.parts_mut().into_iter().try_for_each(|y| mark(y, p))
    }
    let known = p.clone();
    p.expressions().into_iter().try_for_each(|x| mark(x, &known))
}

/// What a text of SQL reads: `{order}` are the rows of a thing, `{mart.sales}` those of an output, and wherever the name of a
/// source stands, a run can put the rows that it may see.
fn resolved(p: &Program, own: &Own) -> Result<Own> {
    let backslash = own.backslash();
    let star = |n: &str, span: Span| Question { items: vec![Named { expr: X::path(&["*"], span), name: None }], by: vec![], each: Some(n.into()), only: None, having: None, span };
    let mut pieces = vec![];
    let mut unknown = vec![];
    // `dictGet('house.rates', ...)`: in quotes too
    let mut objects: BTreeSet<String> = p.objects.iter().filter(|o| mentions(&own.text(), &o.name)).map(|o| o.name.clone()).collect();
    for (i, piece) in own.pieces.iter().enumerate() {
        match piece {
            Piece::Name(n, _) if n == "now" && p.entity(n).is_none() => pieces.push(Piece::Now),
            Piece::Name(n, span) => {
                let q = if p.entity(n).is_some() {
                    star(n, *span)
                } else if let Some(o) = p.outputs.iter().find(|o| o.name == *n) {
                    o.question.clone()
                } else {
                    let all: Vec<String> = p.entities.iter().map(|e| e.name.clone()).chain(p.outputs.iter().map(|o| o.name.clone())).collect();
                    let f = Fault::new(*span, format!("there is no `each {n}` and no table `{n}`"));
                    return Err(match (p.source(n), nearest(n, all.iter())) {
                        (Some(_), _) => f.fix(format!("a source is written without braces: `{n}`")),
                        (_, Some(m)) => f.fix(format!("did you mean `{{{m}}}`?")),
                        _ => f.fix("in braces stands the name of a thing or of a table, or a question: `{order}`, `{revenue by day}`").fix("a brace that belongs to the text is written twice: `{{`"),
                    });
                };
                pieces.push(Piece::Rows(q));
                // `from {order} where order.id > 1`: it has a name, unless the text gives it one
                let next = if let Some(Piece::Text(t)) = own.pieces.get(i + 1) { t.as_str() } else { "" };
                let named = crate::native::tables(&format!("from rows__ {next}"), backslash).first().is_some_and(|r| r.alias != "rows__");
                let inside = own.pieces.get(i.wrapping_sub(1)).is_some_and(|t| matches!(t, Piece::Text(t) if t.trim_end().to_uppercase().ends_with(" IN")));
                if !named && !inside {
                    pieces.push(Piece::Text(format!(" AS {}", crate::sql::q(&crate::native::last_part(n)))));
                }
            }
            Piece::Text(t) => {
                let reads = crate::native::tables(t, backslash);
                let mut marks: Vec<(usize, usize, Piece)> = vec![];
                for r in reads {
                    if p.source(&r.name).is_some() {
                        let alias = if r.alias.is_empty() { String::new() } else { format!(" AS {}", crate::sql::q(&r.alias)) };
                        marks.push((r.from, r.to, Piece::Source(Told { name: r.name.clone(), written: t[r.from..r.to].to_string(), alias, last: r.last, fixed: r.fixed })));
                    } else if p.objects.iter().any(|o| o.name == r.name) {
                        objects.insert(r.name.clone());
                    } else if !unknown.contains(&r.name) {
                        unknown.push(r.name.clone());
                    }
                }
                for n in crate::native::names(t, backslash) {
                    if marks.iter().any(|m| m.0 <= n.from && n.to <= m.1) {
                        continue;
                    }
                    if p.source(&n.name).is_some() {
                        // it stands where this compiler expects no table: as it is, but known
                        marks.push((n.from, n.to, Piece::Source(Told { name: n.name.clone(), written: t[n.from..n.to].to_string(), alias: String::new(), last: false, fixed: true })));
                    } else {
                        let mut parts = crate::native::name_parts(&n.name);
                        let Some(c) = parts.pop() else { continue };
                        let s = crate::native::whole_name(&parts);
                        if p.source(&s).is_some() {
                            marks.push((n.from, n.to, Piece::Column { written: t[n.from..n.to].to_string(), short: format!("{}.{}", crate::sql::q(&crate::native::last_part(&s)), crate::sql::q(&c)) }));
                        }
                    }
                }
                marks.sort_by_key(|m| m.0);
                let mut last = 0;
                for (from, to, piece) in marks {
                    pieces.push(Piece::Text(t[last..from].to_string()));
                    pieces.push(piece);
                    last = to;
                }
                pieces.push(Piece::Text(t[last..].to_string()));
            }
            other => pieces.push(other.clone()),
        }
    }
    Ok(Own { engine: own.engine.clone(), pieces, unknown, objects: objects.into_iter().collect(), span: own.span })
}

/// The rows of a source, as if somebody had described them as a thing of their own.
pub fn rows_of(p: &Program, source: &str) -> Option<&'static Entity> {
    let s = p.source(source)?;
    Some(kept(Entity { name: source.into(), key: s.key.clone(), from: From::Source { name: source.into(), latest: None, only: None }, time: None, counts: None, rules: vec![], links: vec![], attrs: vec![], requires: vec![], stored: None, span: s.span }))
}

pub fn find<'a>(p: &'a Program, e: &'a Entity, name: &str) -> Option<Found<'a>> {
    if let Some(a) = e.attr(name) {
        return Some(Found::Attr(a));
    }
    if let Some(l) = e.link(name) {
        return Some(Found::Link(l));
    }
    columns(p, e).into_iter().find(|c| c.name == name).map(Found::Column)
}

/// The first name of a path. `-> kind` finds its partner by the column `kind`: alone it is the column, with something behind it the partner.
pub fn way<'a>(p: &'a Program, e: &'a Entity, path: &[String]) -> Option<Found<'a>> {
    let name = path.first()?;
    if path.len() == 1
        && e.attr(name).is_none()
        && e.link(name).is_some()
        && let Some(c) = columns(p, e).into_iter().find(|c| c.name == *name)
    {
        return Some(Found::Column(c));
    }
    find(p, e, name)
}

/// Two names of one place that differ only in upper and lower case.
fn one_name<'n>(names: impl Iterator<Item = (&'n String, Span)>) -> Vec<Fault> {
    let mut seen: BTreeMap<String, &String> = BTreeMap::new();
    let of = |(n, span): (&'n String, Span)| {
        let first = *seen.entry(n.to_lowercase()).or_insert(n);
        let f = || Fault::new(span, format!("`{n}` and `{first}` differ only in upper and lower case")).rule("one-definition").why("DuckDB takes them for one name, and so may a reader");
        (first != n).then(|| f().fix("give one of them a name of its own; a column gets one in a view that the source is read through"))
    };
    names.filter_map(of).collect()
}

/// All names that an entity has.
pub fn known(p: &Program, e: &Entity) -> Vec<String> {
    let mut v: Vec<String> = columns(p, e).iter().map(|c| c.name.clone()).collect();
    v.extend(e.attrs.iter().map(|a| a.name.clone()));
    v.extend(e.links.iter().map(|l| l.name.clone()));
    v
}

pub fn nearest<'a>(name: &str, all: impl Iterator<Item = &'a String>) -> Option<&'a String> {
    let distance = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let cost = last + usize::from(ca != *cb);
                last = row[j + 1];
                row[j + 1] = cost.min(row[j] + 1).min(last + 1);
            }
        }
        row[b.len()]
    };
    all.map(|n| (distance(name, n), n)).filter(|(d, n)| *d <= 2.max(n.len() / 3)).min().map(|(_, n)| n)
}

/// The one chain of links from `from` to `to`, or why there is none.
pub fn route(p: &Program, from: &str, to: &str) -> std::result::Result<Vec<String>, Vec<Vec<String>>> {
    let mut found: Vec<Vec<String>> = vec![];
    let mut queue = vec![(from.to_string(), vec![])];
    let mut depth = 0;
    while found.is_empty() && !queue.is_empty() && depth < 6 {
        let mut next = vec![];
        for (at, path) in queue {
            if at == to {
                found.push(path);
                continue;
            }
            for l in p.entity(&at).map(|e| &e.links).into_iter().flatten() {
                let mut q: Vec<String> = path.clone();
                q.push(l.name.clone());
                next.push((l.to.clone(), q));
            }
        }
        queue = next;
        depth += 1;
    }
    if found.len() == 1 { Ok(found.remove(0)) } else { Err(found) }
}

impl<'a> Checker<'a> {
    pub fn new(p: &'a Program) -> Checker<'a> {
        Checker { p, open: vec![], cache: BTreeMap::new(), complete: false, counted: BTreeSet::new(), known: BTreeSet::new(), there: BTreeSet::new(), parts: false, torn: vec![] }
    }

    /// For whoever writes SQL out of a program that has been checked.
    pub fn of_parts(p: &'a Program) -> Self {
        Checker { parts: true, ..Checker::new(p) }
    }

    /// Check everything; collect every fault, not only the first.
    pub fn all(&mut self) -> Vec<Fault> {
        let mut out = vec![];
        if let Some(z) = self.p.zone.as_ref().filter(|z| *z != "UTC" && *z != "Etc/UTC" && (z.starts_with("Etc/") || !z.contains('/'))) {
            out.push(
                Fault::new(self.p.zone_span, format!("'{z}' is a fixed distance from UTC, or a short name that means different things"))
                    .rule("place")
                    .why("a place moves its clocks twice a year; with a fixed distance every day of the other half of the year is wrong")
                    .fix("name a place, such as 'Europe/Prague' or 'America/New_York'; or 'UTC'"),
            );
        }
        for s in &self.p.sources {
            out.extend(self.source(s).err());
        }
        if let Some((t, c)) = &self.p.clock
            && let Some(e) = self.p.entities.iter().find(|e| matches!(&e.from, From::Source { name, .. } if name == t))
        {
            out.push(Fault::new(e.span, format!("`now = {t}.{c}` needs a table with one row, but `{t}` has one for every {}", e.name)).fix("leave `now` out: then it is the time of the run").fix("the latest time of a table is a value: `max(...)`"));
        }
        let engines: Vec<(Span, &str)> = self.p.engine_calls();
        if let Some((span, other)) = engines.iter().find(|c| c.1 != engines[0].1) {
            out.push(Fault::new(*span, format!("one program cannot run on two engines: this is `{other}`, and there is `{}` too", engines[0].1)));
        }
        let there = || ALL.iter().enumerate().map(|(i, d)| format!("`{}.name(...)` {} {}", d.about().word, if i == 0 { "is a function of" } else { "one of" }, d.about().title)).collect::<Vec<_>>().join(", ");
        out.extend(engines.iter().filter(|c| named(c.1).is_none()).map(|(span, n)| Fault::new(*span, format!("there is no engine `{n}`")).fix(there())));
        // names of the compiler's own columns, and of the table that it puts in the place of another one
        let words = |n: &String| if n.ends_with("__") { format!("`{n}`: names that end in two underscores belong to the compiler") } else { format!("`{n}`: this name belongs to the compiler") };
        let own = |n: &str| n.ends_with("__") || ALL.iter().any(|d| d.about().beside.contains(&n));
        for c in self.p.sources.iter().flat_map(|s| &s.columns).filter(|c| own(&c.name)) {
            out.push(Fault::new(c.span, words(&c.name)).fix("read the source through a view that calls it something else").fix(format!("or say why it does not matter: `ignores {} because '...'`", c.name)));
        }
        let names = self.p.entities.iter().flat_map(|e| e.attrs.iter().map(|a| (&a.name, a.span)).chain(e.links.iter().map(|l| (&l.name, l.span))).chain([(&e.name, e.span)]));
        let shown = self.p.outputs.iter().flat_map(|o| o.question.items.iter().chain(&o.question.by)).filter_map(|n| Some((n.name.as_ref()?, n.expr.span)));
        let texts = self.p.entities.iter().filter_map(|e| if let From::Sql { columns, .. } = &e.from { Some(columns) } else { None }).flatten().map(|c| (&c.name, c.span));
        for (n, span) in names.chain(self.p.measures.iter().filter(|m| m.said()).map(|m| (&m.name, m.span))).chain(shown).chain(texts).filter(|(n, _)| own(n)) {
            out.push(Fault::new(span, words(n)));
        }
        for o in self.p.outputs.iter().filter(|o| own(&o.name) || o.name.ends_with("__new")) {
            out.push(Fault::new(o.span, format!("`{}`: names that end in `__` or `__new` belong to the compiler", o.name)));
        }
        for e in &self.p.entities {
            let own = e.attrs.iter().map(|a| (&a.name, a.span)).chain(e.links.iter().map(|l| (&l.name, l.span)));
            out.extend(one_name(columns(self.p, e).into_iter().map(|c| (&c.name, c.span)).chain(own)));
        }
        out.extend(one_name(self.p.entities.iter().map(|e| (&e.name, e.span))));
        out.extend(one_name(self.p.measures.iter().map(|m| (&m.name, m.span))));
        out.extend(one_name(self.p.outputs.iter().map(|o| (&o.name, o.span))));
        // a table that is kept in a house of its own is called there `a_b`
        for (i, o) in self.p.outputs.iter().enumerate() {
            let same = |t: &&Output| t.name != o.name && ALL.iter().any(|d| d.house(&o.name).is_some_and(|n| d.house(&t.name) == Some(n)));
            if let Some(t) = self.p.outputs[..i].iter().find(same) {
                out.push(Fault::new(o.span, format!("`{}` and `{}` would be stored under one name", o.name, t.name)).rule("one-definition").fix("call one of them something else"));
            }
        }
        for e in &self.p.entities {
            match self.entity(e) {
                Ok(()) => (),
                Err(f) => out.push(f),
            }
        }
        for m in &self.p.measures {
            out.extend(if m.entity.is_empty() { self.number(&m.expr, None).err() } else { self.measure(m).err() });
        }
        for o in &self.p.outputs {
            out.extend(self.question(&o.question).err());
            out.extend(two_names(o).err());
        }
        for c in &self.p.claims {
            out.extend(self.question(&c.question).and_then(|()| self.claim(c)).err());
        }
        for x in &self.p.examples {
            out.extend(self.example(x).err());
        }
        out.extend(self.p.entities.iter().filter_map(|e| crate::db::storage(e.stored.as_ref()?, &e.key, Some(&e.name)).err()));
        out.extend(self.p.outputs.iter().filter_map(|o| self.lies(o, o.stored.as_ref()?).err()));
        let mut seen = BTreeSet::new();
        out.retain(|f| seen.insert((f.span, f.title.clone())));
        // a sum over such a value is refused, and the better place to say what then holds is the value itself
        if out.iter().any(|f| f.rule != Some("missing")) {
            self.torn.clear();
        }
        out
    }

    /// Can the two sides of a rule about numbers be compared, and can it ever fail?
    fn claim(&mut self, c: &'a Claim) -> Result<()> {
        let [left, right] = [0, 1].map(|i| &c.question.items[i].expr);
        if canon(left) == canon(right) {
            return Err(Fault::new(c.span, "this rule can never fail: both sides are the same number").rule("made-up").fix("compare it with a number that somebody else counts"));
        }
        self.number(kept(X { span: c.span, e: E::Bin(c.op, Box::new(left.clone()), Box::new(right.clone())) }), None)?;
        let known = |t: Ty| matches!(t, Ty::Int | Ty::Dec | Ty::Float);
        if c.within.is_some() && !(known(self.number(left, None)?.ty) && known(self.number(right, None)?.ty)) {
            return Err(Fault::new(c.span, "`within` needs two numbers"));
        }
        Ok(())
    }

    /// Can a table be stored as its author says?
    fn lies(&self, o: &Output, own: &Own) -> Result<()> {
        if let Some(thing) = &o.question.each {
            return Err(Fault::new(own.span, format!("the rows of `{thing}` are kept once, for every table that shows them")).rule("stored").fix(format!("say `stored` in `each {thing}`")));
        }
        if !o.stored() {
            return Err(Fault::new(own.span, "this is asked when somebody looks, nothing of it is stored").rule("stored").fix("make it a `table`"));
        }
        let key: Vec<String> = o.question.by.iter().enumerate().map(|(n, d)| d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, n))).collect();
        crate::db::storage(own, &key, None)
    }

    /// `customer_id` of an order finds its customer: the sum of such numbers is nothing that anybody wants.
    pub fn finds(&self, e: &'a Entity, name: &str) -> Option<&'a Link> {
        e.links.iter().find(|l| if l.on.is_empty() { self.p.entity(&l.to).is_some_and(|t| t.key.iter().any(|k| k == name)) } else { l.on.iter().any(|x| matches!(&x.e, E::Path(p) if p.len() == 1 && p[0] == name)) })
    }

    /// Do the numbers of small groups add up to the number of the large one? If not: why.
    pub fn adds(&self, x: &'a X, home: Option<&'a Entity>, i: &Info) -> std::result::Result<(), String> {
        let mut leaves = vec![];
        self.leaves(x, home, &mut leaves);
        match &i.sum {
            _ if !matches!(i.ty, Ty::Int | Ty::Dec | Ty::Float | Ty::Unknown) => Err(String::new()),
            Sum::Level(_, t) => Err(format!("a level: adds up over everything but {t}")),
            Sum::Flow(_) if leaves.iter().any(|(_, l)| matches!(&l.e, E::Call(c) if c.distinct)) => Err("counts different ones: does not add up".into()),
            Sum::Flow(_) if leaves.iter().any(|(_, l)| matches!(&l.e, E::Call(c) if !matches!(c.name.as_str(), "sum" | "count"))) => Err("does not add up".into()),
            Sum::Flow(_) => Ok(()),
            Sum::Free => Err(String::new()),
            Sum::Rate(what) => Err(format!("{what}: does not add up")),
        }
    }

    /// What is known about every name: where it is, its name, its type with its unit, and how it adds up.
    pub fn describe(&mut self) -> Vec<[String; 4]> {
        let mut out = vec![];
        // `number`: over many rows; what its groups do is said there
        let row = |home: String, name: &str, own: &str, i: &Info, number: Option<std::result::Result<(), String>>| {
            let mut words = vec![match &i.sum {
                _ if number.is_some() => number.expect("some").err().unwrap_or("adds up".into()),
                _ if !matches!(i.ty, Ty::Int | Ty::Dec | Ty::Float) => String::new(),
                Sum::Free => String::new(),
                Sum::Flow(h) if h.iter().all(|h| h == own) => "adds up".into(),
                Sum::Flow(h) => format!("an amount of one {}, repeated here", h.iter().filter(|h| *h != own).cloned().collect::<Vec<_>>().join(" and one ")),
                Sum::Level(_, t) => format!("a level at {t}"),
                Sum::Rate(A_NAME) => A_NAME.into(),
                Sum::Rate(what) => format!("{what}: does not add up"),
            }];
            for (link, absent) in &i.gaps {
                let link = link.rsplit('.').next().unwrap_or(link);
                words.push(match absent {
                    Absent::Wait => format!("waits for its {link}"),
                    Absent::Empty => format!("missing where there is no {}", last_name(link)),
                    _ => format!("missing without its {link}"),
                });
            }
            if let Some(l) = i.left_out.as_ref().filter(|l| !l.is_empty()) {
                words.push(format!("leaves out what waits for its {}", l.iter().map(|l| l.rsplit('.').next().unwrap_or(l)).collect::<Vec<_>>().join(", ")));
            }
            let unit = if i.unit.is_empty() { String::new() } else { format!(" [{}]", unit_name(&i.unit)) };
            [home, name.to_string(), format!("{}{unit}", i.ty.name()), words.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join("; ")]
        };
        for e in &self.p.entities {
            for n in columns(self.p, e).iter().map(|c| c.name.clone()).filter(|n| e.attr(n).is_none()).chain(e.attrs.iter().map(|a| a.name.clone())) {
                if let Ok(i) = self.path(&[n.clone()], e, e.span) {
                    let mut r = row(format!("each {}", e.name), &n, &e.name, &i, None);
                    self.own_name(&X::path(&[&n], e.span), Some(e), &mut r[2]);
                    if let Some(l) = self.finds(e, &n).filter(|_| r[3] == "adds up" && i.unit.is_empty()) {
                        r[3] = format!("finds its {}", l.name);
                    }
                    out.push(r);
                }
            }
        }
        for m in self.p.measures.iter().filter(|m| m.said()) {
            let home = self.p.entity(&m.entity);
            if let Ok(i) = if m.entity.is_empty() { self.number(&m.expr, None) } else { self.measure(m) } {
                let adds = self.adds(&m.expr, home, &i);
                out.push(row("measure".into(), &m.name, &m.entity, &Info { gaps: BTreeSet::new(), ..i }, Some(adds)));
            }
        }
        for o in &self.p.outputs {
            let root = self.root(&o.question).ok().flatten();
            let own = root.map_or("", |r| r.name.as_str());
            if let (Some(_), Some(r)) = (&o.question.each, root) {
                for i in self.listed_items(&o.question, r) {
                    if let Ok(info) = self.value(kept(i.expr.clone()), r) {
                        let mut line = row(o.name.clone(), &i.name.unwrap_or_default(), own, &info, None);
                        self.own_name(&i.expr, Some(r), &mut line[2]);
                        out.push(line);
                    }
                }
                continue;
            }
            for (n, d) in o.question.by.iter().enumerate() {
                if let Some(r) = root.or_else(|| self.all_homes(&o.question).first().and_then(|h| self.p.entity(h)))
                    && let Ok(x) = self.place(&d.expr, r, root)
                    && let Ok(i) = self.value(kept(x), r)
                {
                    let mut line = row(o.name.clone(), &d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, n)), own, &Info { sum: Sum::Free, ..i }, None);
                    self.own_name(&d.expr, Some(r), &mut line[2]);
                    out.push(line);
                }
            }
            for (n, i) in o.question.items.iter().enumerate() {
                if let Ok(info) = self.number(&i.expr, None) {
                    let adds = self.adds(&i.expr, None, &info);
                    out.push(row(o.name.clone(), &i.name.clone().unwrap_or_else(|| crate::sql::said(&i.expr, n)), "", &Info { gaps: BTreeSet::new(), ..info }, Some(adds)));
                }
            }
        }
        out
    }

    /// A type of the engine by the name that the program gives it; without one, nobody knows it before the engine runs.
    fn own_name(&self, x: &X, e: Option<&'a Entity>, shown: &mut String) {
        let (Some(e), E::Path(p), true) = (e, &x.e, shown.starts_with("unknown")) else { return };
        let ty = match way(self.p, e, p) {
            Some(Found::Column(c)) => Some(c.ty.clone()),
            Some(Found::Attr(a)) => match &a.ty {
                Some(t) => Some(t.clone()),
                None => return self.own_name(&a.expr, Some(e), shown),
            },
            Some(Found::Link(l)) => return self.own_name(&X { e: E::Path(p[1..].to_vec()), span: x.span }, self.p.entity(&l.to), shown),
            None => None,
        };
        if let Some(t) = ty {
            *shown = shown.replacen("unknown", &t, 1);
        }
    }

    fn source(&mut self, s: &Source) -> Result<()> {
        described_once(&s.columns)?;
        s.columns.iter().try_for_each(fits_its_column)?;
        for n in s.arrives.iter().chain(&s.key) {
            if !s.columns.iter().any(|c| c.name == *n) {
                return Err(Fault::new(s.span, format!("source `{}` has no column `{n}`", s.name)));
            }
        }
        if let Some(c) = s.arrives.as_ref().and_then(|a| s.columns.iter().find(|c| c.name == *a)).filter(|c| !matches!(c.ty.as_str(), "time" | "date" | "int")) {
            return Err(Fault::new(c.span, format!("`arrives by {}` needs a time, a day or a number that grows with every load", c.name)));
        }
        Ok(())
    }

    /// A wrong name in an example would be passed over in silence, and the example would hold for another reason.
    fn example(&self, x: &Example) -> Result<()> {
        let no = |span: Span, what: String, name: &str, all: Vec<&String>| {
            let f = Fault::new(span, what);
            match nearest(name, all.iter().copied()) {
                Some(n) => f.fix(format!("did you mean `{n}`?")),
                None => f.fix(format!("there is: {}", all.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "))),
            }
        };
        for (source, row) in &x.given {
            let s = self.p.source(source).ok_or_else(|| no(x.span, format!("this example speaks of a source `{source}`, which is not there"), source, self.p.sources.iter().map(|s| &s.name).collect()))?;
            for (n, v) in row {
                let c = s.columns.iter().find(|c| c.name == *n).ok_or_else(|| no(v.span, format!("source `{source}` has no column `{n}`"), n, s.columns.iter().map(|c| &c.name).collect()))?;
                let moment = |t: &str| t.len() >= 16 && t.as_bytes()[4] == b'-' && t.as_bytes()[13] == b':';
                let fits = match (&v.e, c.ty.as_str()) {
                    (E::Null, _) => {
                        if !c.optional {
                            return Err(Fault::new(v.span, format!("source `{source}` promises a value of `{n}`: this row cannot be")).fix(format!("`{n} {} or null means none` in the source, if it may be missing", c.ty)));
                        }
                        true
                    }
                    (E::Num(d), "int") => !d.contains('.'),
                    (E::Neg(d), "int") => matches!(&d.e, E::Num(d) if !d.contains('.')),
                    (E::Num(_) | E::Neg(_), "decimal" | "float") | (E::Bool(_), "bool") | (E::Date(_), "date") => true,
                    (E::Text(t), "text") => {
                        if let Some(values) = c.values.as_ref().filter(|l| !c.open && !l.contains(t)) {
                            return Err(Fault::new(v.span, format!("'{t}' is not one of the values of this column: {}", values.join(", "))).rule("closed-list"));
                        }
                        true
                    }
                    (E::Text(t), "time") => moment(t),
                    // a value of the engine, as the engine reads it
                    (E::Call(k), t) if crate::world::own_type(t) => k.args.is_empty() && !k.text.is_empty(),
                    _ => false,
                };
                if !fits {
                    return Err(Fault::new(v.span, format!("`{n}` of `{source}` is {}", c.ty)).fix(match c.ty.as_str() {
                        "time" => format!("`{n} '2026-11-01 12:00'`"),
                        "date" => format!("`{n} 2026-11-01`"),
                        "text" => format!("`{n} 'words'`"),
                        t if crate::world::own_type(t) => format!("`{n} {}\"\"\"...\"\"\"`, the value as the engine reads it", t.split_once('.').map_or("click", |t| t.0)),
                        _ => format!("`{n} 1`"),
                    }));
                }
            }
        }
        for (output, row) in &x.then {
            let o = self.p.outputs.iter().find(|o| o.name == *output).ok_or_else(|| no(x.span, format!("this example speaks of `{output}`, which is not there"), output, self.p.outputs.iter().map(|o| &o.name).collect()))?;
            let named = |i: &Named, n: usize| i.name.clone().unwrap_or_else(|| crate::sql::said(&i.expr, n));
            let columns: Vec<String> = match self.root(&o.question) {
                Ok(Some(r)) if o.question.each.is_some() => self.listed_items(&o.question, r).iter().map(|i| named(i, 0)).collect(),
                _ => o.question.by.iter().enumerate().chain(o.question.items.iter().enumerate()).map(|(n, i)| named(i, n)).collect(),
            };
            if let Some((n, v)) = row.iter().flatten().find(|(n, _)| !columns.contains(n)) {
                return Err(no(v.span, format!("`{output}` has no column `{n}`"), n, columns.iter().collect()));
            }
        }
        Ok(())
    }

    fn entity(&mut self, e: &'a Entity) -> Result<()> {
        match &e.from {
            From::Source { name, latest, only } => {
                let s = self.p.source(name).ok_or_else(|| {
                    let f = Fault::new(e.span, format!("there is no source `{name}`"));
                    match nearest(name, self.p.sources.iter().map(|s| &s.name)) {
                        Some(n) => f.fix(format!("did you mean `{n}`?")),
                        None => f.fix(format!("describe it: `source {name} {{ ... }}`")),
                    }
                })?;
                if let Some(l) = latest
                    && !s.columns.iter().any(|c| c.name == *l)
                {
                    return Err(Fault::new(e.span, format!("source `{name}` has no column `{l}`")));
                }
                if let Some(x) = only {
                    self.truth(x, e)?;
                }
                if latest.is_none() && !s.key.is_empty() && s.key.iter().any(|k| !e.key.contains(k)) {
                    return Err(Fault::new(e.span, format!("a row of `{name}` is one ({}), not one ({})", s.key.join(", "), e.key.join(", ")))
                        .rule("key")
                        .why("several rows would stand for one, and every number would count them all")
                        .fix("add `latest by <column>`, or name the whole key"));
                }
            }
            From::Pair { a, b, only } => {
                self.truth(only, e)?;
                // the row of a pair has both keys: what has one name there has to be one value
                let key = |side: &String| self.p.entity(side).map_or(vec!["day".to_string()], |s| s.key.clone());
                let is = |x: &X, side: &String, k: &String| matches!(&x.e, E::Path(p) if p.len() == 2 && p[0] == *side && p[1] == *k);
                for k in key(a).iter().filter(|k| key(b).contains(k)) {
                    if b == "day" {
                        return Err(Fault::new(e.span, format!("`{a}` has a `day` in its key: a row of `{}` would have two of them, its own and that of the {a}", e.name)).rule("one-definition").fix("read the source through a view that calls it something else"));
                    }
                    if !crate::sql::conjuncts(only).iter().any(|c| matches!(&c.e, E::Bin("=", x, y) if is(x, a, k) && is(y, b, k) || is(x, b, k) && is(y, a, k))) {
                        return Err(Fault::new(e.span, format!("the keys of `{a}` and `{b}` both have a `{k}`, and a row of `{}` would have only one", e.name))
                            .rule("one-definition")
                            .why(format!("one of them would be read for the other, and the row would find another `{b}`"))
                            .fix(format!("if it is the same one: `where {a}.{k} = {b}.{k}`"))
                            .fix("if not: read one of the sources through a view that calls it something else"));
                    }
                }
                if b == "day" && days_between(only).is_none() {
                    return Err(Fault::new(only.span, "the days have no first and last day").rule("day").fix("add `day between <first> and <last>`"));
                }
            }
            From::Sql { columns, .. } => described_once(columns).and_then(|()| columns.iter().try_for_each(fits_its_column))?,
        }
        for k in &e.key {
            if self.own(e, k).is_none() {
                return Err(self.unknown(e, k, e.span));
            }
        }
        self.rows_known(e, e.span)?;
        if let From::Sql { own, columns, follows } = &e.from {
            let text = own.text();
            let words: Vec<_> = crate::native::names(&text, own.backslash()).into_iter().filter(|n| !n.quoted).map(|n| (n.name.to_lowercase(), n.to)).collect();
            // `with totals as (...)` is a step that somebody has called so
            let step = |to: usize| text[to..].trim_start().to_lowercase().starts_with("as");
            if words.windows(2).any(|w| w[0].0 == "with" && w[1].0 == "totals" && !step(w[1].1)) {
                return Err(Fault::new(own.span, "the row of `WITH TOTALS` would be lost")
                    .rule("missing")
                    .why("the engine sends it beside the rows, and only rows are stored")
                    .fix("`GROUP BY ... WITH ROLLUP`, or `GROUPING SETS ((day), ())`, gives it as a row")
                    .fix("without a text: a second table with the same number and no `by`"));
            }
            for f in follows {
                self.follows(e, own, columns, f)?;
            }
        }
        for l in &e.links {
            let to = self.p.entity(&l.to).ok_or_else(|| {
                let f = Fault::new(l.span, format!("there is no `each {}`", l.to));
                match nearest(&l.to, self.p.entities.iter().map(|e| &e.name)) {
                    Some(n) => f.fix(format!("did you mean `{n}`?")),
                    None => f,
                }
            })?;
            if let Some(t) = &l.as_of {
                let last = kept(X::path(&[to.key.last().expect("a key")], l.span));
                let (at, theirs) = (self.value(t, e)?.ty, self.value(last, to)?.ty);
                if to.key.len() < 2 || at != theirs || !matches!(at, Ty::Date | Ty::Time) {
                    return Err(Fault::new(l.span, format!("`as of` needs a `{}` that is found by something and a day or a time, in this order; its key is ({})", to.name, to.key.join(", "))).rule("as-of"));
                }
            }
            let parts = to.key.len() - usize::from(l.as_of.is_some());
            if !l.on.is_empty() && l.on.len() != parts {
                return Err(Fault::new(l.span, format!("one `{}` is found by ({}), this link gives {} of {} parts", to.name, to.key[..parts].join(", "), l.on.len(), parts))
                    .rule("one-partner")
                    .why("with a part of the key a row finds several partners and all its numbers are counted several times"));
            }
            for (i, k) in to.key[..parts].iter().enumerate() {
                // a link may have the name of the column that finds its partner
                let column = columns(self.p, e).iter().find(|c| c.name == *k).map(|c| Ty::parse(&c.ty));
                let (x, ty) = match l.on.get(i) {
                    Some(x) => (crate::show::show(x), self.value(x, e)?.ty),
                    None if e.attr(k).is_some() || column.is_some() => (k.clone(), match e.attr(k) {
                        Some(a) => self.attr(e, a)?.ty,
                        None => column.expect("just seen"),
                    }),
                    None => {
                        let f = Fault::new(l.span, format!("`{}` has no `{k}`: by what does it find its {}?", e.name, l.name)).rule("one-partner");
                        let all = known(self.p, e);
                        let like = all.iter().find(|n| **n == format!("{}_{k}", to.name)).or_else(|| all.iter().find(|n| n.contains(&to.name) && **n != l.name)).cloned();
                        return Err(f.fix(format!("say it: `{}{}({})`", if l.whole { "part of " } else { "-> " }, to.name, like.unwrap_or("...".into()))));
                    }
                };
                // two kinds of values are never equal; or worse, an engine finds a way to compare them
                let kind = |t: Ty| match t {
                    Ty::Int | Ty::Dec | Ty::Float => "a number",
                    Ty::Text => "a text",
                    Ty::Date => "a day",
                    Ty::Time => "a time",
                    Ty::Bool => "true or false",
                    Ty::Null | Ty::Unknown => "",
                };
                let (mine, theirs) = (kind(ty), kind(self.value(kept(X::path(&[k], l.span)), to)?.ty));
                if mine != theirs && !mine.is_empty() && !theirs.is_empty() {
                    let f = Fault::new(l.on.get(i).map_or(l.span, |x| x.span), format!("`{x}` is {mine}, but `{k}` of a {} is {theirs}", to.name)).rule("one-partner").why("the two are never equal");
                    return Err(if (mine, theirs) == ("a time", "a day") { f.fix(format!("`day({x})`")) } else { f });
                }
            }
        }
        for a in &e.attrs {
            self.attr(e, a)?;
        }
        if let Some(t) = &e.time {
            self.value(kept(X::path(&[t], e.span)), e)?;
        }
        if let Some(c) = &e.counts {
            self.truth(c, e)?;
        }
        for (x, _) in &e.requires {
            self.truth(x, e)?;
        }
        Ok(())
    }

    /// A thing written in SQL has rows once everything that its text reads has them.
    fn rows_known(&mut self, e: &'a Entity, span: Span) -> Result<()> {
        let From::Sql { own, .. } = &e.from else { return Ok(()) };
        let id = (e.name.clone(), "(its rows)".to_string());
        if self.known.contains(&e.name) {
            return Ok(());
        }
        if self.open.contains(&id) {
            return Err(Fault::new(span, format!("the rows of `{}` would be made from themselves", e.name)).rule("one-value").why(self.open.iter().skip_while(|o| **o != id).chain([&id]).map(|(e, a)| if a.starts_with('(') { format!("`{e}`") } else { format!("`{e}.{a}`") }).collect::<Vec<_>>().join(" needs ")));
        }
        self.open.push(id);
        let there = std::mem::take(&mut self.there);
        let r = own.questions().try_for_each(|q| self.question(q));
        self.there = there;
        self.open.pop();
        r?;
        self.known.insert(e.name.clone());
        Ok(())
    }

    /// `follows raw.events by session_id`: a promise about a text that nobody reads here. What it speaks of must at least be there.
    fn follows(&mut self, e: &'a Entity, own: &'a Own, columns: &'a [Column], f: &'a Follow) -> Result<()> {
        let source = own.sources().into_iter().any(|s| *s == f.input);
        let thing = own.questions().any(|q| q.each.as_ref() == Some(&f.input));
        if !source && !thing {
            let all: Vec<String> = own.sources().into_iter().cloned().chain(own.questions().filter_map(|q| q.each.clone())).collect();
            let g = Fault::new(f.span, format!("the text does not read `{}`", f.input));
            return Err(if all.is_empty() { g.fix("only a source or a thing in the text can be followed: `raw.orders`, `{order}`") } else { g.fix(format!("it reads: {}", all.join(", "))) });
        }
        let to: &'a Entity = if source { rows_of(self.p, &f.input).expect("just seen") } else { self.p.entity(&f.input).expect("just seen") };
        let mut parts: Vec<String> = vec![];
        for (n, b) in f.by.iter().enumerate() {
            self.value(&b.expr, to)?;
            parts.extend(self.key_in(&b.expr, to));
            let name = b.name.clone().unwrap_or_else(|| crate::sql::said(&b.expr, n));
            if !columns.iter().any(|c| c.name == name) {
                return Err(Fault::new(b.expr.span, format!("`{}` has no column `{name}`", e.name)).fix(format!("say what it is called here: `follows {} by {} as {}`", f.input, crate::show::show(&b.expr), e.key[0])));
            }
        }
        if let Some(s) = self.p.source(&f.input).filter(|_| source) {
            if s.arrives.is_none() {
                return Err(Fault::new(f.span, format!("nobody knows which rows of `{}` are new", s.name)).fix(format!("say it in the source: `arrives by <column>`")));
            }
            if s.key.is_empty() {
                return Err(Fault::new(f.span, format!("can a row of `{}` come again with other values?", s.name))
                    .rule("key")
                    .why("the value that it had before would not be asked again")
                    .fix(format!("say in the source what one row is: `key {}`", s.columns.first().map_or("id", |c| c.name.as_str()))));
            }
        }
        Ok(())
    }

    /// Whoever looks at several rows of `e` must know first which of them count.
    fn counting(&mut self, e: &'a Entity, span: Span) -> Result<()> {
        let id = (e.name.clone(), "(which rows count)".to_string());
        if self.counted.contains(&e.name) {
            return Ok(());
        }
        if self.open.contains(&id) {
            return Err(Fault::new(span, format!("which rows of `{}` count would depend on itself", e.name))
                .rule("one-value")
                .why("this looks at the rows that count, and `counts when` asks it which ones they are")
                .fix("choose the rows before: `each ... in SOURCE where ...` leaves them out for good")
                .fix("or mark them with a value and use it in the numbers: `measure m = sum(x) where is_first`"));
        }
        self.open.push(id);
        let wholes: Vec<&'a Entity> = e.links.iter().filter(|l| l.whole).filter_map(|l| self.p.entity(&l.to)).collect();
        let sides = self.sides(e);
        let mut r = e.counts.as_ref().map_or(Ok(()), |c| self.truth(c, e).map(|_| ()));
        for other in wholes.into_iter().chain(sides) {
            r = r.and_then(|()| self.counting(other, span));
        }
        self.open.pop();
        self.counted.insert(e.name.clone());
        r
    }

    /// The things whose pairs these are.
    fn sides(&self, e: &'a Entity) -> Vec<&'a Entity> {
        match &e.from {
            From::Pair { a, b, .. } => [a, b].into_iter().filter_map(|s| self.p.entity(s)).collect(),
            _ => vec![],
        }
    }

    fn own(&self, e: &'a Entity, name: &str) -> Option<Found<'a>> {
        find(self.p, e, name)
    }

    fn unknown(&self, e: &Entity, name: &str, span: Span) -> Fault {
        let f = Fault::new(span, format!("`{}` has no `{name}`", e.name));
        // a partner has it: say the way
        let ways: Vec<String> = e.links.iter().filter(|l| self.p.entity(&l.to).is_some_and(|to| self.own(to, name).is_some())).map(|l| format!("`{}.{name}`", l.name)).collect();
        if !ways.is_empty() {
            return f.fix(format!("its partner has it: {}", ways.join(" or ")));
        }
        match nearest(name, known(self.p, e).iter()) {
            Some(n) => f.fix(format!("did you mean `{n}`?")),
            None => f.fix(format!("`{}` has: {}", e.name, known(self.p, e).join(", "))),
        }
    }

    pub fn attr(&mut self, e: &'a Entity, a: &'a Attr) -> Result<Info> {
        let id = (e.name.clone(), a.name.clone());
        if let Some(i) = self.cache.get(&id) {
            return Ok(i.clone());
        }
        if self.open.contains(&id) {
            let circle: Vec<_> = self.open.iter().chain([&id]).map(|(e, a)| format!("{e}.{a}")).collect();
            return Err(Fault::new(a.span, format!("`{}` is defined by itself", a.name)).why(circle.join(" needs ")));
        }
        self.open.push(id.clone());
        let there = std::mem::take(&mut self.there);
        let r = self.value(&a.expr, e);
        self.there = there;
        self.open.pop();
        let mut i = r?;
        if let Some(t) = &a.ty {
            i = said_type(a.span, &a.name, t, i)?;
        }
        if let Some(u) = &a.unit {
            let want = self.unit(e, u);
            if !i.unit.is_empty() && i.unit != want {
                return Err(Fault::new(a.span, format!("`{}` is said to be {}, but it is {}", a.name, unit_name(&want), unit_name(&i.unit))).rule("unit"));
            }
            i.unit = want;
            if !u.under.is_empty() {
                i.sum = Sum::Rate(PER_UNIT);
            } else if i.sum == Sum::Free {
                i.sum = Sum::Flow(BTreeSet::from([e.name.clone()]));
            }
        }
        self.cache.insert(id, i.clone());
        Ok(i)
    }

    fn unit(&self, e: &Entity, u: &UnitText) -> Unit {
        let mut out = Unit::new();
        for (names, k) in [(&u.over, 1), (&u.under, -1)] {
            for n in names {
                let var = n.contains('.') || columns(self.p, e).iter().any(|c| c.name == *n) || e.attr(n).is_some();
                *out.entry(if var { format!("@{}.{n}", e.name) } else { n.clone() }).or_default() += k;
            }
        }
        out.retain(|_, k| *k != 0);
        out
    }

    /// A condition: true or false, never "unknown because a partner is missing".
    fn truth(&mut self, x: &'a X, e: &'a Entity) -> Result<Info> {
        let i = self.value(x, e)?;
        if !matches!(i.ty, Ty::Bool | Ty::Unknown) {
            return Err(Fault::new(x.span, format!("a condition is needed here, this is {}", i.ty.name())));
        }
        if let Some((link, _)) = i.gaps.iter().find(|g| !self.parts && g.1 != Absent::Empty && (g.1 != Absent::Missing || !self.there.contains(g))) {
            return Err(missing(x.span, link, "a row without a partner would silently fail the condition"));
        }
        Ok(i)
    }

    /// What every row that counts surely has.
    pub fn counted_have(&mut self, e: &'a Entity) -> BTreeSet<(String, Absent)> {
        let wholes = e.links.iter().filter(|l| l.whole).filter_map(|l| self.p.entity(&l.to));
        let all: Vec<_> = std::iter::once(e).chain(wholes).filter_map(|e| Some((e, e.counts.as_ref()?))).collect();
        all.into_iter().flat_map(|(e, c)| self.sure(c, e, false)).collect()
    }

    pub fn value(&mut self, x: &'a X, e: &'a Entity) -> Result<Info> {
        Ok(match &x.e {
            E::Num(n) => Info::plain(if n.contains('.') { Ty::Dec } else { Ty::Int }),
            E::Text(_) => Info::plain(Ty::Text),
            E::Date(_) => Info::plain(Ty::Date),
            E::Bool(_) => Info::plain(Ty::Bool),
            E::Null => Info::plain(Ty::Null),
            E::Path(path) => self.path(path, e, x.span)?,
            E::Not(a) => {
                let i = self.value(a, e)?;
                Info::plain(Ty::Bool).with(&[&i])
            }
            E::Neg(a) => self.value(a, e)?,
            E::IsNull(a, _) => {
                let i = self.value(a, e)?;
                if i.gaps.is_empty() && self.is_total(a, e) {
                    return Err(Fault::new(a.span, "a sum or a count is never missing: over no rows it is 0").rule("missing").fix("ask for the rows: `count(line) = 0`"));
                }
                let mut out = Info::plain(Ty::Bool).with(&[&i]);
                out.gaps.clear();
                out
            }
            E::Else(a, b) => {
                let (ia, ib) = (self.value(a, e)?, self.value(b, e)?);
                self.same_unit(x.span, &ia, &ib, "else")?;
                let mut out = Info { ty: wider(ia.ty, ib.ty), sum: join_sum(&ia, &ib), ..ia.clone() }.with(&[&ib]);
                if ib.ty != Ty::Null {
                    out.gaps = ib.gaps.clone();
                }
                if out.unit.is_empty() {
                    out.unit = ib.unit;
                }
                out
            }
            E::Until(a, _, b, t) => {
                if matches!(t.e, E::Null) {
                    return Err(Fault::new(x.span, format!("`since` needs to know which day a `{}` belongs to", e.name)).fix(format!("add `time <day>` to `each {}`", e.name)));
                }
                let t = self.value(t, e)?;
                let (ia, ib) = (self.value(a, e)?, self.value(b, e)?);
                self.same_unit(x.span, &ia, &ib, "before and since")?;
                Info { ty: wider(ia.ty, ib.ty), sum: join_sum(&ia, &ib), ..ia.clone() }.with(&[&ib, &t])
            }
            E::Case(whens, other) => {
                let mut out: Option<Info> = None;
                let mut conditions = vec![];
                // `case when x is null then ... else x`: what a branch has asked for is there
                let mut passed = BTreeSet::new();
                let known = |mut i: Info, s: &BTreeSet<(String, Absent)>| {
                    i.gaps.retain(|g| !s.contains(g));
                    i
                };
                // where the value is nothing because something is missing, that is still what is missing
                let mut open = BTreeSet::new();
                for (c, v) in whens {
                    conditions.push(known(self.where_there(c, e, &passed)?, &passed));
                    let here = self.sure(c, e, false).union(&passed).cloned().collect();
                    if matches!(v.e, E::Null) {
                        open.extend(self.lacking(c, e, false));
                    }
                    passed.extend(self.sure(c, e, true));
                    let i = known(self.where_there(v, e, &here)?, &here);
                    out = Some(match out {
                        None => i,
                        Some(o) => self.either(v.span, o, i)?,
                    });
                }
                if let Some(v) = other {
                    let i = known(self.where_there(v, e, &passed)?, &passed);
                    out = Some(self.either(v.span, out.unwrap_or(Info::plain(Ty::Null)), i)?);
                }
                if other.as_ref().is_none_or(|v| matches!(v.e, E::Null)) {
                    for (c, _) in whens {
                        open.extend(self.lacking(c, e, true).into_iter().filter(|g| !passed.contains(g)));
                    }
                }
                let mut out = out.unwrap_or(Info::plain(Ty::Null));
                out.gaps.extend(open);
                out.with(&conditions.iter().collect::<Vec<_>>())
            }
            E::In(a, list, _, rest) => {
                let ia = self.value(a, e)?;
                self.listed(a, e, list)?;
                self.listed(a, e, &rest.iter().filter(|t| *t != OTHER).map(|t| X { e: E::Text(t.clone()), span: x.span }).collect::<Vec<_>>())?;
                if let Some(t) = rest.iter().find(|t| list.iter().any(|v| matches!(&v.e, E::Text(v) if v == *t))) {
                    return Err(Fault::new(x.span, format!("'{t}' stands on both sides")).rule("closed-list"));
                }
                let mut parts = vec![];
                for v in list {
                    parts.push(self.value(v, e)?);
                }
                self.neither(x, e, &[(a, &ia)]);
                Info::plain(Ty::Bool).with(&[&ia]).with(&parts.iter().collect::<Vec<_>>())
            }
            E::Between(a, b, c) => {
                let (ia, ib, ic) = (self.value(a, e)?, self.value(b, e)?, self.value(c, e)?);
                self.same_unit(x.span, &ia, &ib, "between")?;
                self.same_unit(x.span, &ia, &ic, "between")?;
                self.neither(x, e, &[(a, &ia), (b, &ib), (c, &ic)]);
                Info::plain(Ty::Bool).with(&[&ia, &ib, &ic])
            }
            E::Like(a, b, _) => {
                let (ia, ib) = (self.value(a, e)?, self.value(b, e)?);
                self.neither(x, e, &[(a, &ia), (b, &ib)]);
                Info::plain(Ty::Bool).with(&[&ia, &ib])
            }
            E::Bin(op, a, b) => self.binary(x, op, a, b, e)?,
            E::Call(c) => self.call(x, c, e)?,
        })
    }

    /// A value that is only asked where these are there.
    fn where_there(&mut self, x: &'a X, e: &'a Entity, there: &BTreeSet<(String, Absent)>) -> Result<Info> {
        let before = self.there.clone();
        self.there.extend(there.iter().cloned());
        let r = self.value(x, e);
        self.there = before;
        r
    }

    /// What is surely there where `x` holds; `no`: where it does not.
    fn sure(&mut self, x: &'a X, e: &'a Entity, no: bool) -> BTreeSet<(String, Absent)> {
        match &x.e {
            E::IsNull(a, there) if *there != no => self.value(a, e).map(|i| i.gaps).unwrap_or_default(),
            E::Bin("and", a, b) if !no => self.sure(a, e, no).union(&self.sure(b, e, no)).cloned().collect(),
            E::Bin("or", a, b) if no => self.sure(a, e, no).union(&self.sure(b, e, no)).cloned().collect(),
            E::Not(a) => self.sure(a, e, !no),
            // `count(payment) > 0`: there is one
            E::Bin(op @ (">" | ">=" | "=" | "!=" | "<"), a, b) => match (&a.e, crate::sql::bare_number(b).as_deref()) {
                (E::Call(c), Some(n)) if c.name == "count" && c.per.is_none() && matches!((*op, n, no), (">" | "!=", "0", false) | (">=", "1", false) | ("=", "0", true) | ("<", "1", true)) => {
                    first_name(a).filter(|n| self.p.entity(n).is_some() && n != &e.name).map(|n| (over(&n, c.filter.as_ref()), Absent::Empty)).into_iter().collect()
                }
                _ => BTreeSet::new(),
            },
            E::Path(p) if p.len() == 1 => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.sure(&a.expr, e, no),
                _ => BTreeSet::new(),
            },
            _ => BTreeSet::new(),
        }
    }

    /// What may be missing where `x` holds, as far as `x` asks about it; `no`: where it does not hold.
    fn lacking(&mut self, x: &'a X, e: &'a Entity, no: bool) -> BTreeSet<(String, Absent)> {
        match &x.e {
            E::IsNull(a, there) if *there == no => self.value(a, e).map(|i| i.gaps).unwrap_or_default(),
            E::Bin("and" | "or", a, b) => self.lacking(a, e, no).union(&self.lacking(b, e, no)).cloned().collect(),
            E::Not(a) => self.lacking(a, e, !no),
            E::Path(p) if p.len() == 1 => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.lacking(&a.expr, e, no),
                _ => BTreeSet::new(),
            },
            _ => BTreeSet::new(),
        }
    }

    /// `amount - discount`: one part is there, the other one is missing for good, and the whole is gone.
    fn torn(&mut self, x: &'a X, e: &'a Entity, parts: &[(&'a X, &Info)]) {
        for (n, (a, i)) in parts.iter().enumerate() {
            let Some(g) = i.gaps.iter().find(|g| matches!(g.1, Absent::Missing | Absent::Empty) && !self.there.contains(*g)) else { continue };
            let Some((_, (b, _))) = parts.iter().enumerate().find(|(m, (b, k))| *m != n && !k.gaps.contains(g) && !constant(b)) else { continue };
            let (link, part) = (last_name(&g.0), bare(a));
            let own = columns(self.p, e).iter().any(|c| c.optional && g.0 == format!("{}.{}", e.name, c.name));
            let f = Fault::new(x.span, if g.1 == Absent::Empty { format!("where there is no `{link}`, all of this is missing, although `{}` is there", bare(b)) } else { format!("where `{link}` is missing, all of this is, although `{}` is there", bare(b)) })
                .rule("missing")
                .why("one part that is missing takes the whole value with it, and nobody is told");
            let f = match i.ty {
                Ty::Text => f.fix(format!("say what stands for it: `({part} else '')`")),
                _ if own => f.fix(format!("nothing is 0 here: say so where `{link}` is described: `or null means 0`")),
                _ if matches!(i.sum, Sum::Flow(_)) => f.fix(format!("nothing is 0 here: `({part} else 0)`")),
                _ => f,
            };
            let f = f.fix(format!("there is no such value then: `case when {} is not null then {} end`", if own { link } else { &part }, bare(x)));
            self.torn.push((e.name.clone(), g.clone(), f));
            return;
        }
    }

    /// `sent_at > due_at` of something that was never sent.
    fn neither(&mut self, x: &'a X, e: &'a Entity, parts: &[(&'a X, &Info)]) {
        for (a, i) in parts {
            let Some(g) = i.gaps.iter().find(|g| matches!(g.1, Absent::Missing | Absent::Empty) && !self.there.contains(*g)) else { continue };
            let (link, part) = (last_name(&g.0), bare(a));
            let f = Fault::new(x.span, format!("where {}, this is neither true nor false", if g.1 == Absent::Empty { format!("there is no `{link}`") } else { format!("`{link}` is missing") }))
                .rule("missing")
                .why("such a row is on neither side, and nobody is told")
                .fix(format!("ask first: `{part} is not null and {}`, or `{part} is null or ...`", bare(x)));
            let f = if i.ty == Ty::Text { f.fix(format!("or say what stands for it: `({part} else 'none')`")) } else { f };
            self.torn.push((e.name.clone(), g.clone(), f));
            return;
        }
    }

    /// Two branches of one value.
    fn either(&self, span: Span, a: Info, b: Info) -> Result<Info> {
        self.same_unit(span, &a, &b, "the branches")?;
        let mut out = Info { sum: join_sum(&a, &b), ty: wider(a.ty, b.ty), ..a.clone() }.with(&[&b]);
        if out.unit.is_empty() {
            out.unit = b.unit;
        }
        Ok(out)
    }

    /// Values of a closed list are compared with names that exist.
    fn listed(&mut self, a: &'a X, e: &'a Entity, with: &[X]) -> Result<()> {
        let Some(values) = self.closed(a, e) else { return Ok(()) };
        for w in with {
            if let E::Text(t) = &w.e
                && !values.contains(t)
            {
                let f = Fault::new(w.span, format!("'{t}' is not one of the values of this column: {}", values.join(", "))).rule("closed-list");
                return Err(match nearest(t, values.iter()) {
                    Some(n) => f.fix(format!("did you mean '{n}'?")),
                    None => f.fix("add it to the list in the source"),
                });
            }
        }
        Ok(())
    }

    /// `sum(line.quantity)`, also under a name.
    fn is_total(&self, x: &X, e: &'a Entity) -> bool {
        match &x.e {
            E::Path(p) if p.len() == 1 => matches!(way(self.p, e, p), Some(Found::Attr(a)) if self.is_total(&a.expr, e)),
            E::Call(c) => matches!(c.name.as_str(), "sum" | "count") && c.per.is_none(),
            _ => false,
        }
    }

    /// The closed list of values behind an expression, when it is a plain column.
    pub fn closed(&self, x: &X, e: &'a Entity) -> Option<Vec<String>> {
        let E::Path(path) = &x.e else { return None };
        let mut at = e;
        for i in 0..path.len() {
            match way(self.p, at, &path[i..])? {
                Found::Link(l) => at = self.p.entity(&l.to)?,
                Found::Column(c) if i + 1 == path.len() => return c.values.clone(),
                Found::Attr(a) if i + 1 == path.len() => return self.closed(&a.expr, at),
                _ => return None,
            }
        }
        None
    }

    fn path(&mut self, path: &[String], e: &'a Entity, span: Span) -> Result<Info> {
        // `count(line)`, seen from a line: the row itself
        if path.is_empty() {
            return Ok(Info::plain(Ty::Int));
        }
        if path == ["now"] && self.own(e, "now").is_none() {
            return Ok(Info { clock: true, ..Info::plain(Ty::Time) });
        }
        // a question may start with the name of its own entity: `order.day`
        if path.len() > 1 && path[0] == e.name && way(self.p, e, path).is_none() {
            return self.path(&path[1..], e, span);
        }
        let Some(found) = way(self.p, e, path) else {
            return Err(match self.p.entity(&path[0]) {
                Some(o) if route(self.p, &o.name, &e.name).is_ok() => Fault::new(span, format!("one `{}` has many `{}`, so `{}` is not one value", e.name, o.name, path.join(".")))
                    .rule("one-value")
                    .fix(format!("say which value you mean: `sum({0})`, `min({0})`, `count({1})`", path.join("."), o.name)),
                _ => self.unknown(e, &path[0], span),
            });
        };
        match found {
            Found::Column(c) => {
                if path.len() > 1 {
                    return Err(Fault::new(span, format!("`{}` is a column, it has no `{}`", path[0], path[1])));
                }
                let ty = Ty::parse(&c.ty);
                let owner = e;
                let mut i = Info::plain(ty);
                if let Some(u) = &c.unit {
                    i.unit = self.unit(owner, u);
                }
                i.sum = match (&c.level_at, &c.unit) {
                    (Some(t), _) => Sum::Level(owner.name.clone(), t.clone()),
                    (_, Some(u)) if !u.under.is_empty() => Sum::Rate(PER_UNIT),
                    (_, None) if ty == Ty::Int && owner.key.contains(&c.name) => Sum::Rate(A_NAME),
                    _ => Sum::Flow(BTreeSet::from([owner.name.clone()])),
                };
                // what nobody has told us, and what does not exist
                match &c.means {
                    Some(Means::Unknown) => _ = i.gaps.insert((format!("{}.{}", e.name, c.name), Absent::Wait)),
                    Some(Means::Nothing) => _ = i.gaps.insert((format!("{}.{}", e.name, c.name), Absent::Missing)),
                    _ => (),
                }
                Ok(of_one(i, owner))
            }
            Found::Attr(a) => {
                if path.len() > 1 {
                    return Err(Fault::new(span, format!("`{}` is a value, it has no `{}`", path[0], path[1])));
                }
                self.attr(e, a)
            }
            Found::Link(l) => {
                let to = self.p.entity(&l.to).ok_or_else(|| Fault::new(l.span, format!("there is no `each {}`", l.to)))?;
                if path.len() == 1 {
                    return Err(Fault::new(span, format!("`{}` is a whole `{}`", path[0], l.to)).fix(format!("name what you need of it: {}", known(self.p, to).into_iter().take(6).map(|n| format!("`{}.{n}`", path[0])).collect::<Vec<_>>().join(", "))));
                }
                self.rows_known(to, span)?;
                for side in self.sides(to) {
                    self.counting(side, span)?;
                }
                let mut i = self.path(&path[1..], to, span)?;
                // the partner was found by equal keys, so "its currency" is "our currency"
                let mut unit = Unit::new();
                for (n, k) in &i.unit {
                    let mapped = n.strip_prefix(&format!("@{}.", to.name)).and_then(|c| {
                        let at = to.key.iter().position(|x| x == c)?;
                        match l.on.get(at).map(|x| &x.e) {
                            Some(E::Path(q)) if q.len() == 1 => Some(format!("@{}.{}", e.name, q[0])),
                            Some(E::Text(t)) => Some(t.clone()),
                            None => Some(format!("@{}.{c}", e.name)),
                            _ => None,
                        }
                    });
                    // any other column of the partner keeps the way that leads to it
                    let far = || n.strip_prefix(&format!("@{}.", to.name)).map_or(n.clone(), |c| format!("@{}.{}.{c}", e.name, l.name));
                    *unit.entry(mapped.unwrap_or_else(far)).or_default() += k;
                }
                i.unit = unit;
                if matches!(l.absent, Absent::Missing | Absent::Wait) {
                    i.gaps.insert((format!("{}.{}", e.name, l.name), l.absent));
                }
                for x in l.on.iter().chain(&l.as_of) {
                    let k = self.value(x, e)?;
                    i.level = i.level.max(k.level);
                    i.clock |= k.clock;
                    i.moody |= k.moody;
                }
                Ok(of_one(i, e))
            }
        }
    }

    fn same_unit(&self, span: Span, a: &Info, b: &Info, what: &str) -> Result<()> {
        let free = |i: &Info| i.unit.is_empty() && i.sum == Sum::Free;
        if a.unit == b.unit || free(a) || free(b) || a.ty == Ty::Null || b.ty == Ty::Null {
            return Ok(());
        }
        Err(Fault::new(span, format!("{what}: {} and {} are not the same", unit_name(&a.unit), unit_name(&b.unit)))
            .rule("unit")
            .why("the result would be a number of nothing")
            .fix("convert one side first, for example with a rate"))
    }

    fn binary(&mut self, x: &'a X, op: &'static str, a: &'a X, b: &'a X, e: &'a Entity) -> Result<Info> {
        let (ia, ib) = if matches!(op, "and" | "or") {
            // `x is not null and x > 5`: the right side is only asked where there is an x
            let (sa, sb) = (self.sure(a, e, op == "or"), self.sure(b, e, op == "or"));
            let (mut ia, mut ib) = (self.where_there(a, e, &sb)?, self.where_there(b, e, &sa)?);
            ia.gaps.retain(|g| !sb.contains(g));
            ib.gaps.retain(|g| !sa.contains(g));
            (ia, ib)
        } else {
            (self.value(a, e)?, self.value(b, e)?)
        };
        let both = |i: Info| i.with(&[&ia, &ib]);
        match op {
            "and" | "or" => Ok(both(Info::plain(Ty::Bool))),
            "=" | "!=" | "<" | ">" | "<=" | ">=" => {
                let text = |t: Ty| matches!(t, Ty::Text);
                if (text(ia.ty) && ib.ty.number() && ib.ty != Ty::Unknown && ib.ty != Ty::Null) || (text(ib.ty) && ia.ty.number() && ia.ty != Ty::Unknown && ia.ty != Ty::Null) {
                    return Err(Fault::new(x.span, format!("{} is compared with {}", ia.ty.name(), ib.ty.name())));
                }
                if (ia.ty == Ty::Time && ib.ty == Ty::Date) || (ia.ty == Ty::Date && ib.ty == Ty::Time) {
                    return Err(Fault::new(x.span, "a time is compared with a day")
                        .rule("day")
                        .why("which moment starts the day depends on the zone")
                        .fix("compare days: `day(<time>)` uses the zone of the project"));
                }
                if matches!(a.e, E::Null) || matches!(b.e, E::Null) {
                    return Err(Fault::new(x.span, "nothing is equal to null, and nothing is different from it").rule("always").fix(format!("`{0} is null`, `{0} is not null`", bare(if matches!(a.e, E::Null) { b } else { a }))));
                }
                self.listed(a, e, std::slice::from_ref(b))?;
                self.listed(b, e, std::slice::from_ref(a))?;
                self.same_unit(x.span, &ia, &ib, "compared")?;
                self.neither(x, e, &[(a, &ia), (b, &ib)]);
                Ok(both(Info::plain(Ty::Bool)))
            }
            "||" => {
                self.torn(x, e, &[(a, &ia), (b, &ib)]);
                Ok(both(Info::plain(Ty::Text)))
            }
            "+" | "-" => {
                if matches!(ia.ty, Ty::Date | Ty::Time) || matches!(ib.ty, Ty::Date | Ty::Time) {
                    if ia.ty == Ty::Time || ib.ty == Ty::Time {
                        return Err(Fault::new(x.span, "a moment has no unit to count in: hours or days?")
                            .rule("day")
                            .fix("`hours(later - earlier)`, `minutes(...)` and `seconds(...)` count time, `day(later) - day(earlier)` counts days")
                            .fix("`day(moment) + 30` is the day 30 days later"));
                    }
                    let whole = |t: Ty| matches!(t, Ty::Int | Ty::Unknown | Ty::Null);
                    let ty = match (ia.ty, op, ib.ty) {
                        (Ty::Date, "-", Ty::Date) => Ty::Int,
                        (Ty::Date, _, n) if whole(n) => Ty::Date,
                        (n, "+", Ty::Date) if whole(n) => Ty::Date,
                        (l, _, r) => {
                            return Err(Fault::new(x.span, format!("a {} {op} a {} means nothing", l.name(), r.name()))
                                .rule("day")
                                .fix("`day + 30` is the day 30 days later, `later - earlier` counts the days between two days"));
                        }
                    };
                    return Ok(both(Info::plain(ty)));
                }
                self.numbers(x.span, op, &ia, &ib)?;
                self.same_unit(x.span, &ia, &ib, if op == "+" { "added" } else { "subtracted" })?;
                self.torn(x, e, &[(a, &ia), (b, &ib)]);
                let unit = if ia.unit.is_empty() { ib.unit.clone() } else { ia.unit.clone() };
                Ok(both(Info { unit, sum: join_sum(&ia, &ib), ..Info::plain(wider(ia.ty, ib.ty)) }))
            }
            "*" | "/" | "%" => {
                self.numbers(x.span, op, &ia, &ib)?;
                let mut unit = ia.unit.clone();
                for (n, k) in &ib.unit {
                    *unit.entry(n.clone()).or_default() += if op == "*" { *k } else { -*k };
                }
                unit.retain(|_, k| *k != 0);
                let sum = match (&ia.sum, &ib.sum, op) {
                    (Sum::Free, s, "*") => s.clone(),
                    (Sum::Free, Sum::Flow(_) | Sum::Level(..), "/") => Sum::Rate(ONE_OVER),
                    (Sum::Rate(ONE_OVER), Sum::Flow(_) | Sum::Level(..), "*") | (Sum::Flow(_) | Sum::Level(..), Sum::Rate(ONE_OVER), "*") => Sum::Rate("a ratio"),
                    (s, Sum::Free, _) => s.clone(),
                    (Sum::Flow(h), Sum::Rate(_), _) => Sum::Flow(h.clone()),
                    (Sum::Rate(_), Sum::Flow(h), "*") => Sum::Flow(h.clone()),
                    (Sum::Level(a, b), Sum::Rate(_), _) | (Sum::Rate(_), Sum::Level(a, b), "*") => Sum::Level(a.clone(), b.clone()),
                    (Sum::Flow(_) | Sum::Level(..), Sum::Flow(_) | Sum::Level(..), "/") => Sum::Rate("a ratio"),
                    // a product of two flows is a flow only if both belong to one row and one of them has no unit
                    (Sum::Flow(a), Sum::Flow(b), "*") => Sum::Flow(a.union(b).cloned().collect()),
                    _ => Sum::Rate("a ratio"),
                };
                // an amount that is there is lost with the factor that is not; a price without a quantity is nothing anyway
                let amount = |i: &Info| matches!(i.sum, Sum::Flow(_) | Sum::Level(..));
                let lost = |i: &Info, k: &Info| i.gaps.iter().any(|g| g.1 == Absent::Missing && !k.gaps.contains(g)) && amount(k);
                if lost(&ia, &ib) || lost(&ib, &ia) {
                    self.torn(x, e, &[(a, &ia), (b, &ib)]);
                }
                let ty = if op == "/" { Ty::Float } else { wider(ia.ty, ib.ty) };
                Ok(both(Info { unit, sum, ..Info::plain(ty) }))
            }
            _ => Ok(both(Info::plain(Ty::Unknown))),
        }
    }

    fn numbers(&self, span: Span, op: &str, a: &Info, b: &Info) -> Result<()> {
        for i in [a, b] {
            if !i.ty.number() {
                return Err(Fault::new(span, format!("`{op}` needs numbers, this is {}", i.ty.name())));
            }
        }
        Ok(())
    }

    fn call(&mut self, x: &'a X, c: &'a Call, e: &'a Entity) -> Result<Info> {
        let aggregate = c.gathers();
        let moody = self.native(x.span, c)?;
        if let Some((per, order)) = &c.per {
            // over the siblings that share `per`
            self.counting(e, x.span)?;
            // who is there: of the row itself what was asked before, of its siblings only what `counts when` says
            let all = self.counted_have(e);
            let own = std::mem::replace(&mut self.there, all.clone());
            let mut parts = vec![];
            if let Some(f) = &c.filter {
                let sure = self.sure(f, e, false);
                self.there.extend(sure);
            }
            for a in c.args.iter().chain(per).chain(order.iter().map(|o| &o.0)) {
                parts.push(self.value(a, e)?);
            }
            if let Some(f) = &c.filter {
                self.there = all.clone();
                parts.push(self.truth(f, e)?);
            }
            self.there = own;
            let parts_only = self.parts;
            let known = |i: &Info, a: Option<Absent>| i.gaps.iter().find(|g| !parts_only && a.is_none_or(|a| a == g.1) && !(g.1 == Absent::Missing && all.contains(g))).map(|g| g.0.clone());
            for (x, i) in per.iter().zip(&parts[c.args.len()..]) {
                let there = self.there.clone();
                if let Some(link) = i.gaps.iter().find(|g| !self.parts && g.1 != Absent::Empty && !there.contains(g) && !(g.1 == Absent::Missing && all.contains(g))).map(|g| &g.0) {
                    let n = link.rsplit('.').next().unwrap_or(link);
                    return Err(Fault::new(x.span, format!("`{n}` may be missing here"))
                        .rule("missing")
                        .why("all rows without one would be siblings of each other")
                        .fix(format!("say what holds without one: `case when {n} is null then ... else ... end`"))
                        .fix(format!("or leave them out of everything: `counts when {n} is not null`")));
                }
            }
            for (x, i) in order.iter().map(|o| &o.0).zip(&parts[c.args.len() + per.len()..]) {
                if let Some(link) = known(i, Some(Absent::Missing)) {
                    return Err(missing(x.span, &link, "a row without a partner has no place in the order"));
                }
            }
            if (aggregate || c.native().is_some()) && !matches!(c.name.as_str(), "first" | "last") {
                for (x, i) in c.args.iter().zip(&parts) {
                    if let Some(link) = known(i, Some(Absent::Missing)) {
                        return Err(missing(x.span, &link, "rows without a partner would silently drop out of the value"));
                    }
                }
            }
            let first = parts.first().cloned().unwrap_or(Info::plain(Ty::Int));
            if !aggregate && !matches!(c.name.as_str(), "next" | "previous" | "rank" | "row") && !c.name.contains('.') {
                return Err(no_function(x.span, &c.name));
            }
            if matches!(c.name.as_str(), "next" | "previous" | "rank" | "row" | "first" | "last") && order.is_empty() {
                return Err(Fault::new(x.span, format!("`{}` needs an order", c.name)).fix("add `by <column>` after `per ...`"));
            }
            let sum = match c.name.as_str() {
                "sum" | "count" => Sum::Rate("a total that is repeated on every row"),
                "next" | "previous" => first.sum.clone(),
                _ => Sum::Rate("a value of the whole group"),
            };
            let ty = match c.name.as_str() {
                "count" | "rank" | "row" => Ty::Int,
                "avg" => Ty::Float,
                n if n.contains('.') => Ty::Unknown,
                _ => first.ty,
            };
            let unit = if c.native().is_some() { self.unit_said(x.span, c, e, &parts[..c.args.len()])? } else { first.unit.clone() };
            let mut out = Info { ty, unit, sum, moody, ..Info::plain(ty) }.with(&parts.iter().collect::<Vec<_>>());
            out.level += 1;
            // the first one has none before it, and of those that fit there may be none
            match c.name.as_str() {
                "next" | "previous" => _ = out.gaps.insert((format!("{} {}", c.name, e.name), Absent::Empty)),
                "min" | "max" | "avg" | "first" | "last" if c.filter.is_some() => _ = out.gaps.insert((over(&e.name, c.filter.as_ref()), Absent::Empty)),
                _ => (),
            }
            return Ok(out);
        }
        if aggregate {
            return self.summary(x, c, e);
        }
        if c.name == "split" {
            let (whole, weight) = (self.value(&c.args[0], e)?, self.value(&c.args[1], e)?);
            let to = first_name(&c.args[0]).and_then(|n| e.link(&n)).map(|l| l.to.clone()).unwrap_or_default();
            if !whole.ty.number() || !matches!(&whole.sum, Sum::Flow(h) if h.len() == 1 && h.contains(&to)) {
                return Err(Fault::new(c.args[0].span, "this is no amount of the whole, it cannot be split").rule("split").why("a price or a rate is the same for every row; only an amount has parts"));
            }
            if !matches!(&weight.sum, Sum::Free) && !matches!(&weight.sum, Sum::Flow(h) if h.len() == 1 && h.contains(&e.name)) {
                return Err(Fault::new(c.args[1].span, format!("the weight must be an amount of the `{}` itself", e.name)).rule("split"));
            }
            let sum = self.value(&c.args[2], e)?;
            return Ok(Info { ty: Ty::Float, unit: whole.unit.clone(), sum: Sum::Flow(BTreeSet::from([e.name.clone()])), ..Info::plain(Ty::Float) }.with(&[&whole, &weight, &sum]));
        }
        if matches!(c.name.as_str(), "hours" | "minutes" | "seconds") {
            // the one place where two moments may be subtracted: here it has a unit and a direction
            if let [X { e: E::Bin("-", a, b), .. }] = &c.args[..] {
                let (a, b) = (self.value(a, e)?, self.value(b, e)?);
                if a.ty == Ty::Time && b.ty == Ty::Time {
                    let ty = if c.name == "seconds" { Ty::Int } else { Ty::Float };
                    return Ok(Info { ty, unit: Unit::from([(c.name.trim_end_matches('s').to_string(), 1)]), sum: Sum::Flow(BTreeSet::from([e.name.clone()])), ..Info::plain(ty) }.with(&[&a, &b]));
                }
            }
            return Err(Fault::new(x.span, format!("`{0}` needs two moments: `{0}(later - earlier)`", c.name)).rule("day").fix("between two days: `later - earlier` is the number of days"));
        }
        if matches!(c.name.as_str(), "days_between" | "seconds_between" | "date_diff" | "datediff" | "dateDiff") {
            return Err(Fault::new(x.span, format!("which one is earlier in `{}`? The engines do not agree", c.name)).rule("day").fix("`day(later) - day(earlier)` counts days").fix("`hours(later - earlier)`, `minutes(...)` and `seconds(...)` count time"));
        }
        let mut parts = vec![];
        for a in &c.args {
            parts.push(self.value(a, e)?);
        }
        let all: Vec<&Info> = parts.iter().collect();
        let one = parts.first().cloned();
        let same = |i: Option<Info>| i.unwrap_or(Info::plain(Ty::Unknown));
        if matches!(c.name.as_str(), "day" | "week" | "month" | "quarter" | "year" | "hour" | "weekday")
            && one.as_ref().is_some_and(|i| i.ty == Ty::Unknown)
        {
            return Err(Fault::new(c.args[0].span, "is this a day or a moment? Nobody but the engine knows")
                .rule("day")
                .why("which day a moment belongs to depends on the zone, and a day has none")
                .fix("give it a name and say its type: `opened_at time = click.parseDateTimeBestEffort(...)`"));
        }
        Ok(match c.name.as_str() {
            "day" | "week" | "month" | "quarter" | "year" => {
                if let Some(i) = &one
                    && !matches!(i.ty, Ty::Date | Ty::Time | Ty::Unknown)
                {
                    return Err(Fault::new(x.span, format!("`{}` needs a day or a time, this is {}", c.name, i.ty.name())));
                }
                if one.as_ref().is_some_and(|i| i.ty == Ty::Time) && self.p.zone.is_none() {
                    return Err(Fault::new(x.span, "which day a moment belongs to depends on the zone").rule("day").fix("say it once for the project: `days in 'Europe/Prague'`"));
                }
                Info::plain(Ty::Date).with(&all)
            }
            "abs" | "round" | "floor" | "ceil" | "greatest" | "least" => {
                if matches!(c.name.as_str(), "greatest" | "least") {
                    self.torn(x, e, &c.args.iter().zip(&parts).collect::<Vec<_>>());
                }
                let mut i = same(one);
                for o in &parts[1.min(parts.len())..] {
                    if c.name != "round" {
                        self.same_unit(x.span, &i, o, &c.name)?;
                        i.sum = join_sum(&i, o);
                        i.ty = wider(i.ty, o.ty);
                    }
                }
                i.with(&all)
            }
            "lower" | "upper" | "trim" | "text" | "replace" | "concat" | "substr" => {
                if c.name == "concat" {
                    self.torn(x, e, &c.args.iter().zip(&parts).collect::<Vec<_>>());
                }
                Info::plain(Ty::Text).with(&all)
            }
            "int" => Info { ty: Ty::Int, ..same(one) },
            "float" => Info { ty: Ty::Float, ..same(one) },
            "date" => Info::plain(Ty::Date).with(&all),
            "hour" | "weekday" => {
                if one.as_ref().is_some_and(|i| i.ty == Ty::Time) && self.p.zone.is_none() {
                    return Err(Fault::new(x.span, format!("which {} it is depends on the zone", c.name)).rule("day").fix("say it once for the project: `days in 'Europe/Prague'`"));
                }
                Info { sum: Sum::Rate("a place in the calendar"), ..Info::plain(Ty::Int) }.with(&all)
            }
            "length" => Info { sum: Sum::Flow(BTreeSet::from([e.name.clone()])), ..Info::plain(Ty::Int) }.with(&all),
            n if !n.contains('.') => return Err(no_function(x.span, n)),
            // nobody knows what a function of the engine does: what it is given stays what it is, a price or an amount of somebody else
            _ => {
                let mut i = same(one);
                for o in &parts[1.min(parts.len())..] {
                    i.sum = join_sum(&i, o);
                    if i.unit.is_empty() {
                        i.unit = o.unit.clone();
                    }
                }
                if c.unit.is_some() {
                    i.unit = self.unit_said(x.span, c, e, &parts)?;
                    // an amount of this row, times rates and asked about words and days: its author says that EUR come out of it
                    let numbers: Vec<&Info> = parts.iter().filter(|p| !matches!(p.ty, Ty::Text | Ty::Date | Ty::Time | Ty::Bool)).collect();
                    let own = |p: &&&Info| matches!(&p.sum, Sum::Flow(h) if h.len() == 1 && h.contains(&e.name));
                    if !i.unit.is_empty() && i.unit.values().all(|n| *n > 0) && numbers.iter().filter(own).count() == 1 && numbers.iter().all(|p| own(&p) || matches!(p.sum, Sum::Free | Sum::Rate(PER_UNIT))) {
                        i.sum = Sum::Flow(BTreeSet::from([e.name.clone()]));
                    }
                }
                Info { ty: Ty::Unknown, moody, ..i }.with(&all)
            }
        })
    }

    /// What this compiler has to know about a function or a text of the engine, because a refresh would go wrong in silence:
    /// does it look at other rows, does it make rows, can it say something else tomorrow?
    fn native(&self, span: Span, c: &Call) -> Result<bool> {
        let Some((engine, name)) = c.native() else { return Ok(false) };
        if c.at_last.is_some() && c.args.len() != 1 {
            return Err(Fault::new(span, format!("`at last` takes the last of one value, `{engine}.{name}` is given {}", c.args.len())).rule("level"));
        }
        let siblings = format!("among siblings, say who they are: `{engine}.{}(x) per customer_id by ordered_at`", name.split('(').next().unwrap_or(name));
        if c.text.is_empty() {
            let window = crate::native::window(engine, name) && !c.many;
            match crate::native::not_of_one_row(engine, name) {
                Some(_) if window && c.per.is_some() => (),
                Some(why) => {
                    let f = Fault::new(span, format!("`{engine}.{name}` {why}, this is a value of one row")).rule("one-value");
                    return Err(if window { f.fix(siblings) } else if why.starts_with("makes") { f.fix("several rows out of one are rows of another thing: `each tag is one (article, tag) from click\"\"\"SELECT ...\"\"\" { ... }`") } else { f.why("every refresh reads other rows together").fix("a place among siblings: `previous(x) per customer_id by ordered_at`") });
                }
                None if c.per.is_some() && !c.many && !window => return Err(Fault::new(span, format!("`{engine}.{name}` makes one value of one row, it has no siblings")).rule("one-value").fix("leave `per ...` out")),
                None => (),
            }
            return Ok(c.moody());
        }
        let text = c.text.join("x");
        let backslash = crate::db::backslash(engine);
        let calls = crate::native::calls(&text, backslash);
        if crate::native::names(&text, backslash).iter().any(|n| n.name.eq_ignore_ascii_case("select")) {
            return Err(Fault::new(span, "a question inside of a value")
                .rule("one-value")
                .why("no refresh would know that its answer has changed")
                .fix("the value of a partner: a link, `-> customer`")
                .fix(format!("rows that only SQL can say are a thing of their own: `each ... is one <key> from {engine}\"\"\"SELECT ...\"\"\" {{ ... }}`")));
        }
        if calls.iter().any(|n| n.eq_ignore_ascii_case("over")) {
            return Err(Fault::new(span, "a window over rows that only the engine sees").rule("one-value").why("no refresh would know which rows have to be computed again").fix(siblings.replace(&format!("{engine}.sql"), &format!("{engine}.sum"))));
        }
        for f in &calls {
            if let Some(why) = crate::native::not_of_one_row(engine, f) {
                return Err(Fault::new(span, format!("`{f}` {why}, this is a value of one row")).rule("one-value").fix("several rows out of one are rows of another thing: `each tag is one (article, tag) from click\"\"\"SELECT ...\"\"\" { ... }`"));
            }
        }
        Ok(c.moody())
    }

    /// The 90th part of amounts in EUR is EUR, their number is none: what a function of the engine gives, its author says.
    fn unit_said(&self, span: Span, c: &Call, e: &Entity, parts: &[Info]) -> Result<Unit> {
        let given: Vec<&Info> = parts.iter().filter(|i| !i.unit.is_empty()).collect();
        let name = if c.text.is_empty() { c.name.clone() } else { "this text of the engine".into() };
        let Some(said) = &c.unit else {
            let Some(i) = given.first() else { return Ok(Unit::new()) };
            let one = unit_name(&i.unit);
            return Err(Fault::new(span, format!("`{name}` is given {one}: what does it give back?"))
                .rule("unit")
                .why("this compiler does not know what the functions of an engine do")
                .fix(format!("the same: write `[{}]` behind it, or behind the name of the number", i.unit.iter().filter(|u| *u.1 > 0).map(|u| u.0.rsplit('.').next().unwrap_or(u.0).to_string()).collect::<Vec<_>>().join("*")))
                .fix("a number without a unit: write `[1]`"));
        };
        let unit = self.unit(e, said);
        // out of a map, a text of JSON, a dictionary: there nobody could say it earlier
        if given.is_empty() && (!c.objects.is_empty() || parts.iter().any(|i| !matches!(i.ty, Ty::Int | Ty::Dec | Ty::Float))) {
            return Ok(unit);
        }
        match unit.keys().find(|k| !given.iter().any(|i| i.unit.contains_key(*k))) {
            Some(n) => Err(Fault::new(span, format!("`{name}` is said to give {}, but nothing that it is given is {}", unit_name(&unit), unit_name(&Unit::from([(n.clone(), 1)])))).rule("unit").fix("say the unit where the amount is described: in the source").fix("a rate has a unit too: take it out, `rate float = ... [EUR/currency]`, and multiply here")),
            None => Ok(unit),
        }
    }

    /// `first(line.price)`: rows have no order of their own.
    fn ordered(&self, x: &X, c: &Call) -> Result<()> {
        if !matches!(c.name.as_str(), "first" | "last") {
            return Ok(());
        }
        Err(Fault::new(x.span, format!("which row is the {} one?", c.name))
            .rule("one-value")
            .why("rows have no order of their own: every refresh could take another one")
            .fix(format!("among siblings, say by what: `{}(x) per customer_id by ordered_at`", c.name))
            .fix("of many rows: mark it, `is_last = at = max(at) per order_id`, and ask for it, `max(line.status) where line.is_last`"))
    }

    /// The parts of the key that a value gives: the column itself, or a partner that is found by it.
    pub fn key_in(&self, x: &X, e: &'a Entity) -> Vec<String> {
        let E::Path(p) = &x.e else { return vec![] };
        let rest = X { e: E::Path(p[1.min(p.len())..].to_vec()), span: x.span };
        match way(self.p, e, p) {
            Some(Found::Column(c)) => vec![c.name.clone()],
            Some(Found::Attr(a)) => self.key_in(&a.expr, e),
            Some(Found::Link(l)) => {
                let Some(to) = self.p.entity(&l.to) else { return vec![] };
                let found = |k: String| if l.on.is_empty() { vec![k] } else { to.key.iter().position(|n| *n == k).and_then(|i| l.on.get(i)).map(|x| self.key_in(x, e)).unwrap_or_default() };
                self.key_in(&rest, to).into_iter().flat_map(found).collect()
            }
            None if p.len() > 1 && p[0] == e.name => self.key_in(&rest, e),
            None => vec![],
        }
    }

    /// `sum(line.cost)` inside `order`: one value from many rows of another entity.
    fn summary(&mut self, x: &'a X, c: &'a Call, e: &'a Entity) -> Result<Info> {
        let from = c.args.first().and_then(|a| first_name(a)).unwrap_or_default();
        let child = self.p.entity(&from).filter(|_| self.own(e, &from).is_none()).ok_or_else(|| {
            Fault::new(x.span, format!("`{}` counts many rows, but one `{}` is one row", c.name, e.name))
                .rule("one-value")
                .fix(format!("a number over all rows is a measure: `measure name = {}(...)`", c.name))
                .fix(format!("a value over the rows that share something: `{}(...) per <column>`", c.name))
        })?;
        self.ordered(x, c)?;
        self.rows_known(child, x.span)?;
        self.counting(child, x.span)?;
        let links: Vec<_> = child.links.iter().filter(|l| l.to == e.name).collect();
        if links.len() != 1 {
            return Err(Fault::new(x.span, format!("`{}` has {} links to `{}`", child.name, links.len(), e.name)));
        }
        let mut i = self.aggregate(c, child, true)?;
        // `the currency of its order`, asked by the order, is the order's own currency
        let up = format!("@{}.{}.", child.name, links[0].name);
        i.unit = i.unit.into_iter().map(|(n, k)| (n.strip_prefix(&up).map_or(n.clone(), |c| format!("@{}.{c}", e.name)), k)).collect();
        i.left_out = None;
        let mut out = Info { sum: if c.name == "sum" || c.name == "count" { Sum::Flow(BTreeSet::from([e.name.clone()])) } else { Sum::Rate("one value of many") }, ..i };
        out.level += 1;
        // a sum over nothing is 0, and the last one of none is nothing
        if matches!(c.name.as_str(), "min" | "max" | "avg" | "first" | "last") || c.native().is_some_and(|(g, f)| !crate::native::sums(g, f) && !f.to_lowercase().starts_with("count") && !f.to_lowercase().starts_with("uniq")) {
            out.gaps.insert((over(&child.name, c.filter.as_ref()), Absent::Empty));
        }
        Ok(out)
    }

    /// The rules for one number over many rows of `e`. `inside`: the arguments start with the entity's name.
    fn aggregate(&mut self, c: &'a Call, e: &'a Entity, inside: bool) -> Result<Info> {
        let there = self.counted_have(e);
        let before = std::mem::replace(&mut self.there, there);
        let r = self.gathered(c, e, inside);
        self.there = before;
        r
    }

    fn gathered(&mut self, c: &'a Call, e: &'a Entity, inside: bool) -> Result<Info> {
        let strip = |a: &'a X| -> &'a X { if inside { kept(without(a, &e.name)) } else { a } };
        let place = c.args.first().map_or(e.span, |a| a.span);
        let moody = self.native(place, c)?;
        // what adds up like `sum` obeys the rules of `sum`, whoever wrote it
        let like = match c.native() {
            Some((g, f)) if crate::native::sums(g, f) => "sum",
            Some((_, f)) if matches!(f.to_lowercase().as_str(), "avg" | "mean") => "avg",
            Some(_) => "",
            None => c.name.as_str(),
        };
        let mut deps = vec![];
        if let Some(f) = &c.filter {
            deps.push(self.truth(strip(f), e)?);
        }
        if let Some(f) = &e.counts {
            deps.push(self.truth(f, e)?);
        }
        for l in e.links.iter().filter(|l| l.whole) {
            if let Some(w) = self.p.entity(&l.to)
                && let Some(f) = &w.counts
            {
                deps.push(self.truth(f, w)?);
            }
        }
        let deps: Vec<&Info> = deps.iter().collect();
        let mut out = BTreeSet::new();
        for f in c.filter.iter().map(strip).chain(&e.counts) {
            self.known_only(f, e, &mut out)?;
        }
        let Some(arg) = c.args.first().map(strip) else {
            if c.native().is_some() {
                return Ok(Info { sum: Sum::Rate("one value of many"), left_out: Some(out), moody, ..Info::plain(Ty::Unknown) }.with(&deps));
            }
            return Ok(Info { sum: Sum::Flow(BTreeSet::from([e.name.clone()])), left_out: Some(out), ..Info::plain(Ty::Int) }.with(&deps));
        };
        if c.name == "count" && matches!(&arg.e, E::Path(p) if p.is_empty()) {
            return Ok(Info { sum: Sum::Flow(BTreeSet::from([e.name.clone()])), left_out: Some(out), ..Info::plain(Ty::Int) }.with(&deps));
        }
        if c.native().is_some()
            && let Some(a) = c.args.iter().find(|a| matches!(&strip(a).e, E::Path(p) if p.is_empty()))
        {
            return Err(Fault::new(a.span, format!("`{0}` is a whole `{0}`", e.name)).fix(format!("name what you need of it: {}", known(self.p, e).into_iter().take(6).map(|n| format!("`{}.{n}`", e.name)).collect::<Vec<_>>().join(", "))));
        }
        if c.native().is_some() && c.at_last.is_some() && c.args.len() != 1 {
            return Err(Fault::new(place, "`at last` with several values is a gap of this prototype"));
        }
        if let Some(f) = &c.filter {
            let sure = self.sure(strip(f), e, false);
            self.there.extend(sure);
        }
        let mut i = self.value(arg, e)?.with(&deps);
        // of a pair each half may wait
        for a in c.args.iter().skip(1).filter(|_| c.native().is_none()) {
            i = i.with(&[&self.value(strip(a), e)?]);
        }
        if c.native().is_some() {
            let parts = c.args.iter().map(|a| self.value(strip(a), e)).collect::<Result<Vec<_>>>()?;
            for (a, p) in c.args.iter().zip(&parts).skip(1).filter(|_| like == "sum") {
                self.adds_in(strip(a), p, c, e)?;
            }
            let unit = self.unit_said(place, c, e, &parts)?;
            i = Info { ty: Ty::Unknown, moody, ..i }.with(&parts.iter().collect::<Vec<_>>());
            self.fits_in(arg, &i, like, c, e)?;
            i.unit = unit;
        }
        // `where x is not null`: somebody has said so; and the last `sent_at` is one of those that there are
        let mut said = BTreeSet::new();
        for f in c.filter.iter().map(strip).chain(&e.counts) {
            said.extend(self.sure(f, e, false));
        }
        if let E::Path(p) = &arg.e
            && let Some(Found::Column(k)) = way(self.p, e, p)
            && matches!(k.means, Some(Means::Nothing))
        {
            let g = (format!("{}.{}", e.name, k.name), Absent::Missing);
            if (like == "avg" || matches!(c.name.as_str(), "min" | "max")) && !self.there.contains(&g) {
                let f = Fault::new(arg.span, format!("rows without `{}` are not in this, and it looks like an answer for all of them", k.name)).rule("missing");
                let f = f.why(if like == "avg" { "an average over some of the rows is another number than one over all of them" } else { "the last end of those that are over says nothing about the one that still goes on" });
                self.torn.push((e.name.clone(), g.clone(), f.fix(format!("only those that have one are meant: `{}({}) where {} is not null`", c.name, k.name, k.name)).fix(format!("a missing one stands for something: say so where `{}` is described: `or null means ...`", k.name))));
            }
            said.insert(g);
        }
        i.gaps.retain(|g| g.1 != Absent::Missing || !said.contains(g));
        if let Some((link, _)) = i.gaps.iter().find(|(_, a)| !self.parts && *a == Absent::Missing) {
            return Err(missing(arg.span, link, "rows without a partner would silently drop out of the number"));
        }
        out.extend(i.gaps.iter().filter(|g| g.1 == Absent::Wait).map(|g| g.0.clone()));
        let i = Info { left_out: Some(out), ..i };
        if c.name == "count" {
            return Ok(Info { ty: Ty::Int, unit: Unit::new(), sum: Sum::Flow(BTreeSet::from([e.name.clone()])), ..i });
        }
        if matches!(c.name.as_str(), "sum" | "avg") && !i.ty.number() {
            return Err(Fault::new(arg.span, format!("`{}` needs a number, this is {}", c.name, i.ty.name())));
        }
        if c.native().is_none() {
            self.fits_in(arg, &i, like, c, e)?;
        }
        if let Some((t, per)) = &c.at_last {
            let mut given: Vec<String> = vec![];
            for y in std::iter::once(t).chain(per) {
                self.value(strip(y), e)?;
                given.extend(self.key_in(strip(y), e));
            }
            if e.key.iter().any(|k| !given.contains(k)) {
                let (at, names) = (crate::show::show(t), |v: Vec<String>| if v.len() == 1 { v[0].clone() } else { format!("({})", v.join(", ")) });
                let rest: Vec<String> = e.key.iter().filter(|k| !self.key_in(strip(t), e).contains(k)).cloned().collect();
                return Err(Fault::new(arg.span, format!("one `{}` is one {}, but the last `{at}` is taken per {}", e.name, names(e.key.clone()), names(per.iter().map(crate::show::show).collect())))
                    .rule("level")
                    .why(format!("of several rows with one `{at}` only one would be counted, and chance says which"))
                    .fix(format!("`{}(...) at last {at} per {}`", c.name, names(rest))));
            }
        }
        let ty = if c.name == "avg" { Ty::Float } else { i.ty };
        let sum = match (c.name.as_str(), &c.at_last) {
            ("sum", None) => Sum::Flow(BTreeSet::from([e.name.clone()])),
            ("sum", Some((t, _))) => Sum::Level(e.name.clone(), bare(t)),
            _ => Sum::Rate("one value of many"),
        };
        Ok(Info { ty, sum, ..i })
    }

    /// Can what is given to `like` be added, or averaged? `sum` of prices, levels and names is an amount of nothing.
    fn fits_in(&self, arg: &X, i: &Info, like: &str, c: &Call, e: &Entity) -> Result<()> {
        if like == "avg"
            && c.at_last.is_none()
            && !c.at_every
            && let Sum::Level(_, at) = &i.sum
        {
            let one = e.key.iter().filter(|k| *k != at).cloned().collect::<Vec<_>>().join(", ");
            return Err(Fault::new(arg.span, format!("this is a level at a `{at}`: an average over what?"))
                .rule("level")
                .why(format!("a row is one {one} on one {at}, so the average mixes both, and what was counted more often weighs more"))
                .fix(format!("over the {one}s, each with its last count: `avg(...) at last {at} per {}`", if one.contains(", ") { format!("({one})") } else { one.clone() }))
                .fix(format!("over every count that was taken: `avg(...) at every {at}`")));
        }
        if like == "avg" && matches!(i.sum, Sum::Rate("a ratio" | ONE_OVER)) {
            return Err(Fault::new(arg.span, "the average of ratios is not the ratio of the whole")
                .rule("ratio")
                .why("a day with one order would weigh as much as a day with a thousand")
                .fix("define the parts and divide them last: `measure m = sum(a) / sum(b)`"));
        }
        if like == "sum" { self.adds_in(arg, i, c, e) } else { Ok(()) }
    }

    fn adds_in(&self, arg: &X, i: &Info, c: &Call, e: &Entity) -> Result<()> {
        {
            match &i.sum {
                Sum::Free => (),
                Sum::Rate(A_NAME) => {
                    return Err(Fault::new(arg.span, format!("`{}` is a part of the key of `{}`: a name, not an amount", bare(arg), e.name))
                        .rule("adds-up")
                        .why("the sum of numbers that only tell rows apart is no amount of anything")
                        .fix(format!("the rows: `count()`; the different ones: `count(distinct {})`", bare(arg))));
                }
                Sum::Rate(what) => {
                    return Err(Fault::new(arg.span, format!("this is {what}, it does not add up"))
                        .rule(if matches!(*what, "a ratio" | ONE_OVER) { "ratio" } else { "adds-up" })
                        .why("the sum of prices, rates or shares is no amount of anything")
                        .fix("multiply it by a quantity first, or use `avg`, `min`, `max`"));
                }
                Sum::Level(owner, at) => {
                    let ok = c.at_last.as_ref().is_some_and(|(t, _)| matches!(&t.e, E::Path(p) if p.last() == Some(at)));
                    if *owner != e.name {
                        return Err(repeated(arg.span, owner, &e.name));
                    }
                    if !ok {
                        return Err(Fault::new(arg.span, format!("this is a level at a `{at}`, a sum over several {at}s counts the same pieces again"))
                            .rule("level")
                            .fix(format!("take the last one: `sum(...) at last {at} per {}`", e.key.iter().filter(|k| *k != at).cloned().collect::<Vec<_>>().join(", "))));
                    }
                }
                Sum::Flow(homes) => {
                    if let Some(other) = homes.iter().find(|h| **h != e.name) {
                        return Err(repeated(arg.span, other, &e.name));
                    }
                }
            }
        }
        Ok(())
    }

    /// `where money is not null`: the number leaves out the rows whose money waits.
    fn known_only(&mut self, f: &'a X, e: &'a Entity, out: &mut BTreeSet<String>) -> Result<()> {
        match &f.e {
            E::Bin("and", a, b) => self.known_only(a, e, out).and_then(|()| self.known_only(b, e, out)),
            E::IsNull(a, true) => {
                out.extend(self.value(a, e)?.gaps.into_iter().filter(|g| g.1 == Absent::Wait).map(|g| g.0));
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Two numbers in one formula must be made of the same rows, or the result is wrong whenever something waits.
    fn same_rows(&self, x: &X, a: (&X, &Info), b: (&X, &Info)) -> Result<Option<BTreeSet<String>>> {
        let (Some(l), Some(r)) = (&a.1.left_out, &b.1.left_out) else { return Ok(a.1.left_out.clone().or(b.1.left_out.clone())) };
        if l == r || self.complete {
            return Ok(Some(l.union(r).cloned().collect()));
        }
        let (link, less, more) = l.difference(r).next().map(|n| (n, a.0, b.0)).or(r.difference(l).next().map(|n| (n, b.0, a.0))).expect("they differ");
        let link = link.rsplit('.').next().unwrap_or(link);
        Err(Fault::new(x.span, format!("`{}` leaves out the rows that wait for their `{link}`, `{}` counts them", crate::show::show(less), crate::show::show(more)))
            .rule("same-rows")
            .why("the two numbers are made of different rows, so the result is wrong whenever something waits")
            .fix(format!("leave the same rows out of both: add `where {} is not null` to `{}`", self.summed(less).unwrap_or(format!("{link}.<value>")), crate::show::show(more)))
            .fix(format!("or write `complete({})`: empty as long as something waits", bare(x))))
    }

    /// What a number sums up, in the words of its author.
    fn summed(&self, x: &X) -> Option<String> {
        match &x.e {
            E::Path(p) if p.len() == 1 => self.p.measure(&p[0]).and_then(|m| self.summed(&m.expr)),
            E::Call(c) if c.gathers() && c.name != "count" => c.args.first().map(bare),
            _ => x.parts().into_iter().find_map(|p| self.summed(p)),
        }
    }

    /// The links that numbers of a formula wait for, `complete(...)` aside.
    fn waits_for(&mut self, x: &'a X, home: Option<&'a Entity>, out: &mut BTreeSet<String>) -> Result<()> {
        match &x.e {
            E::Call(c) if matches!(c.name.as_str(), "complete" | "waiting") => Ok(()),
            E::Path(p) if p.len() == 1 => match self.p.measure(&p[0]) {
                Some(m) => self.waits_for(&m.expr, self.p.entity(&m.entity).or(home), out),
                None => Ok(()),
            },
            E::Call(c) if c.per.is_none() && !c.of_groups() && c.gathers() => {
                let i = self.number(x, home)?;
                // a filter `is not null` was somebody's decision, an empty value in the sum was not
                out.extend(i.gaps.into_iter().filter(|g| g.1 == Absent::Wait).map(|g| g.0));
                Ok(())
            }
            _ => x.parts().into_iter().try_for_each(|p| self.waits_for(p, home, out)),
        }
    }

    fn measure(&mut self, m: &'a Measure) -> Result<Info> {
        let e = self.p.entity(&m.entity).ok_or_else(|| Fault::new(m.span, format!("there is no `each {}`", m.entity)))?;
        let mut i = self.number(&m.expr, Some(e))?;
        if let Some(t) = &m.ty {
            i = said_type(m.span, &m.name, t, i)?;
        }
        if let Some(u) = &m.unit {
            let want = self.unit(e, u);
            if i.unit != want {
                return Err(Fault::new(m.span, format!("`{}` is said to be {}, but it is {}", m.name, unit_name(&want), unit_name(&i.unit))).rule("unit"));
            }
        }
        Ok(i)
    }

    /// An expression over numbers: aggregates of the home entity, other measures, arithmetic.
    pub fn number(&mut self, x: &'a X, home: Option<&'a Entity>) -> Result<Info> {
        match &x.e {
            E::Call(c) if c.per.is_none() && c.gathers() => {
                self.ordered(x, c)?;
                let e = home.ok_or_else(|| Fault::new(x.span, "this number does not say whose rows it counts").fix("move the measure into the `each` whose rows it counts"))?;
                self.aggregate(c, e, false)
            }
            E::Call(c) if matches!(c.name.as_str(), "waiting" | "complete") => {
                let a = c.args.first().ok_or_else(|| Fault::new(x.span, format!("`{}` of which number?", c.name)).fix(format!("`{}(revenue)`", c.name)))?;
                let before = std::mem::replace(&mut self.complete, true);
                let i = self.number(a, home);
                self.complete = before;
                let i = i?;
                let mut links = BTreeSet::new();
                self.waits_for(a, home, &mut links)?;
                if links.is_empty() {
                    return Err(Fault::new(x.span, "nothing in this number can wait").fix(format!("`{}(...)` needs a number that uses a link with `or wait`", c.name)));
                }
                if c.name == "complete" {
                    return Ok(Info { left_out: None, gaps: BTreeSet::new(), sum: Sum::Rate("empty as long as something waits"), ..i });
                }
                Ok(Info { sum: Sum::Flow(BTreeSet::new()), ..Info::plain(Ty::Int) })
            }
            E::Call(c) if c.of_groups() => {
                let a = c.args.first().ok_or_else(|| Fault::new(x.span, format!("`{}` of which number?", c.name)).fix(format!("`{}(revenue)`", c.name)))?;
                let i = self.number(a, home)?;
                match c.name.as_str() {
                    "rank" => Ok(Info::plain(Ty::Int)),
                    "previous" => Ok(i),
                    "total" => Ok(Info { sum: Sum::Rate("a total that is repeated in every group"), ..i }),
                    _ => {
                        // `complete(revenue)` adds up where all of it is known, and is empty elsewhere
                        let whole = if let E::Call(c) = &a.e && c.name == "complete" { c.args.first() } else { None };
                        let adds = match whole {
                            Some(b) => {
                                let before = std::mem::replace(&mut self.complete, true);
                                let i = self.number(b, home);
                                self.complete = before;
                                self.adds(b, home, &i?)
                            }
                            None => self.adds(a, home, &i),
                        };
                        if adds.is_err() {
                            return Err(Fault::new(a.span, "this number does not add up over days").rule("adds-up").why("the same customers, pieces or shares would be counted in several days"));
                        }
                        Ok(Info { sum: Sum::Level(String::new(), "time".into()), ..i })
                    }
                }
            }
            E::Call(c) if c.per.is_some() => Err(Fault::new(x.span, format!("`{}(...) per ...` is a value of single rows", c.name)).fix("the total of a number over coarser groups is written `revenue per month`").fix("its place among the groups is `rank(revenue) per month`")),
            E::Call(c) => {
                if !is_function(&c.name) {
                    return Err(no_function(x.span, &c.name));
                }
                let mut out = Info::plain(Ty::Unknown);
                let mut parts: Vec<Info> = vec![];
                for (n, a) in c.args.iter().enumerate() {
                    let i = self.number(a, home)?;
                    if n == 0 {
                        out = i.clone();
                    } else {
                        if matches!(c.name.as_str(), "greatest" | "least") {
                            self.same_unit(x.span, &out, &i, &c.name)?;
                            out.ty = wider(out.ty, i.ty);
                        }
                        out.left_out = self.same_rows(x, (&c.args[0], &out), (a, &i))?;
                        (out.clock, out.moody) = (out.clock || i.clock, out.moody || i.moody);
                    }
                    parts.push(i);
                }
                if c.native().is_some() {
                    out.moody |= self.native(x.span, c)?;
                    if c.unit.is_some() {
                        let e = home.or(self.p.entities.first()).ok_or_else(|| Fault::new(x.span, "there is no `each` yet"))?;
                        out.unit = self.unit_said(x.span, c, e, &parts)?;
                    }
                }
                Ok(match c.name.as_str() {
                    "abs" | "round" | "floor" | "ceil" | "greatest" | "least" => out,
                    "int" => Info { ty: Ty::Int, ..out },
                    "float" => Info { ty: Ty::Float, ..out },
                    "hour" | "weekday" | "length" => Info { left_out: out.left_out, ..Info::plain(Ty::Int) },
                    "lower" | "upper" | "trim" | "replace" | "concat" | "substr" | "text" => Info { left_out: out.left_out, ..Info::plain(Ty::Text) },
                    n if n.contains('.') => Info { ty: Ty::Unknown, ..out },
                    _ => Info { left_out: out.left_out, ..Info::plain(Ty::Date) },
                })
            }
            E::Path(p) if p[0].is_empty() => Ok(Info::plain(Ty::Unknown)),
            E::Path(p) if p.len() == 1 => {
                let m = self.p.measure(&p[0]).ok_or_else(|| {
                    let f = Fault::new(x.span, format!("there is no number `{}`", p[0]));
                    let names: Vec<String> = self.p.measures.iter().filter(|m| m.said()).map(|m| m.name.clone()).collect();
                    match nearest(&p[0], names.iter()) {
                        Some(n) => f.fix(format!("did you mean `{n}`?")),
                        None => f.fix(format!("numbers are: {}", names.join(", "))),
                    }
                })?;
                let i = self.number(&m.expr, self.p.entity(&m.entity).or(home))?;
                m.ty.as_ref().map_or(Ok(i.clone()), |t| said_type(m.span, &m.name, t, i.clone()))
            }
            E::Path(p) => Err(Fault::new(x.span, format!("`{}` is a value of one row, not a number over many", p.join("."))).rule("one-value").fix("put it after `by`, or aggregate it in a measure")),
            E::Bin(op, a, b) => {
                let (ia, ib) = (self.number(a, home)?, self.number(b, home)?);
                if matches!(*op, "+" | "-" | "=" | "!=" | "<" | ">" | "<=" | ">=") {
                    self.same_unit(x.span, &ia, &ib, "numbers")?;
                }
                let left_out = if matches!(*op, "and" | "or") { None } else { self.same_rows(x, (a, &ia), (b, &ib))? };
                let mut unit = ia.unit.clone();
                if matches!(*op, "*" | "/") {
                    for (n, k) in &ib.unit {
                        *unit.entry(n.clone()).or_default() += if *op == "*" { *k } else { -*k };
                    }
                    unit.retain(|_, k| *k != 0);
                }
                let ty = match *op {
                    "=" | "!=" | "<" | ">" | "<=" | ">=" | "and" | "or" => Ty::Bool,
                    "/" => Ty::Float,
                    _ => wider(ia.ty, ib.ty),
                };
                let sum = match (&ia.sum, &ib.sum, *op) {
                    (Sum::Flow(a), Sum::Flow(b), "+" | "-") => Sum::Flow(a.union(b).cloned().collect()),
                    (Sum::Flow(h), Sum::Free, "*" | "/") | (Sum::Free, Sum::Flow(h), "*") => Sum::Flow(h.clone()),
                    (_, _, "/") => Sum::Rate("a ratio"),
                    _ => Sum::Rate("a formula"),
                };
                Ok(Info { ty, unit, sum, left_out, ..Info::plain(ty) }.with(&[&ia, &ib]))
            }
            E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::Null => self.value(x, self.p.entities.first().ok_or_else(|| Fault::new(x.span, "there is no `each` yet"))?),
            E::Neg(a) => self.number(a, home),
            E::Else(a, b) => {
                let (ia, ib) = (self.number(a, home)?, self.number(b, home)?);
                self.same_unit(x.span, &ia, &ib, "else")?;
                let left_out = self.same_rows(x, (a, &ia), (b, &ib))?;
                Ok(Info { left_out, ..self.either(x.span, ia, ib)? })
            }
            E::Case(whens, other) => {
                let mut out: Option<Info> = None;
                for v in whens.iter().map(|w| &w.1).chain(other.as_deref()) {
                    let i = self.number(v, home)?;
                    out = Some(match out {
                        None => i,
                        Some(o) => {
                            let left_out = o.left_out.iter().chain(&i.left_out).flatten().cloned().collect::<BTreeSet<_>>();
                            let some = o.left_out.is_some() || i.left_out.is_some();
                            Info { left_out: some.then_some(left_out), ..self.either(v.span, o, i)? }
                        }
                    });
                }
                let mut conditions = vec![];
                for (c, _) in whens {
                    conditions.push(self.number(c, home)?);
                }
                Ok(out.unwrap_or(Info::plain(Ty::Null)).with(&conditions.iter().collect::<Vec<_>>()))
            }
            // a condition
            _ => {
                let mut infos = vec![];
                for p in x.parts() {
                    infos.push(self.number(p, home)?);
                }
                Ok(Info::plain(Ty::Bool).with(&infos.iter().collect::<Vec<_>>()))
            }
        }
    }

    /// The entity that the names after `by` belong to; none if the numbers only share the calendar or a common partner.
    pub fn root(&self, q: &'a Question) -> Result<Option<&'a Entity>> {
        if let Some(n) = &q.each {
            return self.p.entity(n).map(Some).ok_or_else(|| Fault::new(q.span, format!("there is no `each {n}`")));
        }
        let homes = self.all_homes(q);
        if homes.is_empty() {
            return Err(Fault::new(q.span, "this question has no number").fix("start with a measure, for example `revenue by day`"));
        }
        // the entity that all others lead to
        Ok(homes.iter().find(|h| homes.iter().all(|o| o == *h || route(self.p, o, h).is_ok())).and_then(|h| self.p.entity(h)))
    }

    pub fn all_homes(&self, q: &Question) -> Vec<String> {
        let mut homes = vec![];
        for i in q.items.iter().map(|i| &i.expr).chain(&q.having) {
            self.homes(i, None, &mut homes);
        }
        homes
    }

    /// The day a row belongs to: its own, or that of the whole it is a part of.
    pub fn time_of(&self, e: &Entity, span: Span) -> Option<X> {
        if let Some(t) = &e.time {
            return Some(X::path(&[t], span));
        }
        e.links.iter().filter(|l| l.whole).find_map(|l| {
            let t = self.time_of(self.p.entity(&l.to)?, span)?;
            Some(map_paths(&t, &|p| std::iter::once(l.name.clone()).chain(p.iter().cloned()).collect()))
        })
    }

    /// A name of a question, seen from the rows of `home`.
    pub fn place(&self, x: &X, home: &'a Entity, root: Option<&'a Entity>) -> Result<X> {
        let r = root.unwrap_or(home);
        let way = |to: &Entity| -> Result<Vec<String>> {
            if to.name == home.name {
                return Ok(vec![]);
            }
            route(self.p, &home.name, &to.name).map_err(|many| {
                if many.len() > 1 {
                    return Fault::new(x.span, format!("a `{}` leads to `{}` in {} ways", home.name, to.name, many.len()))
                        .rule("one-partner")
                        .why(many.iter().map(|m| m.join(".")).collect::<Vec<_>>().join(" or "));
                }
                Fault::new(x.span, format!("this splits by `{}`, but one `{}` has many `{}`", to.name, home.name, to.name))
                    .rule("repeated")
                    .why(format!("every `{}` would be counted once per `{}`", home.name, to.name))
                    .fix(format!("split by something a `{}` has one of", home.name))
                    .fix(format!("or define a number on `{}`, for example `count(distinct {})`", to.name, home.key.join(", ")))
            })
        };
        let mut fault = None;
        let out = place_paths(x, &mut |p| {
            let go = |to: &Entity, rest: &[String]| way(to).map(|w| X { e: E::Path(w.into_iter().chain(rest.iter().cloned()).collect()), span: x.span });
            let calendar = p.len() == 1 && matches!(p[0].as_str(), "day" | "week" | "month" | "quarter" | "year");
            let call = |t: X| X { e: E::Call(Box::new(Call { name: p[0].clone(), args: vec![t], ..Call::default() })), span: x.span };
            let own = self::way(self.p, r, p);
            // `day` is a name of the root, but every row has a calendar of its own: a night is not a night of its booking's day
            let two = |time: &String| *time != p[0] && !matches!(&own, Some(Found::Attr(a)) if canon(&a.expr) == canon(&call(X::path(&[time], x.span))));
            let clash = || {
                Fault::new(x.span, format!("`{0}` is a value of `{1}`, and `{1}` belongs to another {0} by its `time {2}`", p[0], r.name, r.time.clone().unwrap_or_default()))
                    .rule("day")
                    .why("the numbers side by side would be of different days")
                    .fix(format!("the value: `by {}.{}`", r.name, p[0]))
                    .fix(format!("the calendar: give the value of `{}` another name", r.name))
            };
            if calendar && own.is_some() && (home.name != r.name || root.is_none()) {
                let same = go(r, r.time.as_slice()).ok();
                match self.time_of(home, x.span) {
                    // its day is the day of the root: the root's own word for it
                    Some(t) if home.name != r.name && same.as_ref().is_none_or(|s| canon(s) != canon(&t)) => {
                        if r.time.as_ref().is_some_and(two) {
                            fault = Some(clash());
                        }
                        return call(t);
                    }
                    Some(_) if home.name == r.name && r.time.as_ref().is_some_and(two) => fault = Some(clash()),
                    _ => (),
                }
            }
            let r = if own.is_some() {
                go(r, p)
            } else if p.len() > 1 && p[0] == r.name {
                go(r, &p[1..])
            } else if let Some(to) = self.p.entity(&p[0]).filter(|_| p.len() > 1) {
                go(to, &p[1..])
            } else if calendar {
                match self.time_of(home, x.span) {
                    Some(t) => Ok(call(t)),
                    None => Err(Fault::new(x.span, format!("which {} does a `{}` belong to?", p[0], home.name)).fix(format!("add `time <day>` to `each {}`", home.name))),
                }
            } else {
                Ok(X { e: E::Path(p.to_vec()), span: x.span })
            };
            r.unwrap_or_else(|f| {
                fault = Some(f);
                X { e: E::Null, span: x.span }
            })
        });
        fault.map_or(Ok(out), Err)
    }

    /// The columns of `*`: what the source says and what we made of it, without the bookkeeping of versions.
    pub fn star(&self, e: &'a Entity, span: Span) -> Vec<Named> {
        let mut names: Vec<String> = vec![];
        let hidden: Vec<&String> = match &e.from {
            From::Source { name, latest, .. } => latest.iter().chain(self.p.source(name).and_then(|s| s.arrives.as_ref())).collect(),
            _ => vec![],
        };
        for n in columns(self.p, e).iter().map(|c| &c.name).chain(e.attrs.iter().map(|a| &a.name)) {
            // `_step = ...`: a value on the way, not for readers of the table
            if !hidden.contains(&n) && !names.contains(n) && !n.starts_with('_') {
                names.push(n.clone());
            }
        }
        names.into_iter().map(|n| Named { expr: X::path(&[&n], span), name: Some(n) }).collect()
    }

    /// The items of `... of each order`, `*` spelled out; a later item replaces an earlier one of the same name.
    pub fn listed_items(&self, q: &Question, e: &'a Entity) -> Vec<Named> {
        let mut out: Vec<Named> = vec![];
        for (n, i) in q.items.iter().enumerate() {
            if matches!(&i.expr.e, E::Path(p) if p == &["*"]) {
                out.extend(self.star(e, i.expr.span));
                continue;
            }
            // `customer.* else 0`: what a partner says, its key aside
            let (x, other) = match &i.expr.e {
                E::Else(a, b) => (&**a, Some(b)),
                _ => (&i.expr, None),
            };
            if let E::Path(p) = &x.e
                && let [l, star] = &p[..]
                && star == "*"
                && let Some(to) = e.link(l).and_then(|l| self.p.entity(&l.to))
            {
                for n in self.star(to, x.span) {
                    let name = n.name.expect("a star names its columns");
                    if to.key.contains(&name) || out.iter().any(|o| o.name.as_ref() == Some(&name)) {
                        continue;
                    }
                    let value = X::path(&[l, &name], x.span);
                    // `else 0` is for amounts: an unknown moment stays unknown
                    let amount = columns(self.p, to).iter().find(|c| c.name == name).is_none_or(|c| matches!(c.ty.as_str(), "int" | "decimal" | "float"));
                    let expr = match other.filter(|_| amount) {
                        Some(o) => X { span: x.span, e: E::Else(Box::new(value), o.clone()) },
                        None => value,
                    };
                    out.push(Named { expr, name: Some(name) });
                }
                continue;
            }
            let name = i.name.clone().unwrap_or_else(|| crate::sql::said(&i.expr, n));
            let item = Named { expr: i.expr.clone(), name: Some(name.clone()) };
            match out.iter_mut().find(|o| o.name.as_ref() == Some(&name)) {
                Some(o) => *o = item,
                None => out.push(item),
            }
        }
        out
    }

    /// The entities whose rows an expression over numbers counts.
    pub fn homes(&self, x: &X, home: Option<&str>, out: &mut Vec<String>) {
        match &x.e {
            E::Path(p) if p.len() == 1 => {
                if let Some(m) = self.p.measure(&p[0]) {
                    let h = if m.entity.is_empty() { home.map(str::to_string) } else { Some(m.entity.clone()) };
                    self.homes(&m.expr, h.as_deref(), out);
                }
            }
            E::Call(c) if c.per.is_none() && c.gathers() => {
                if let Some(h) = home
                    && !out.iter().any(|o| o == h)
                {
                    out.push(h.to_string());
                }
            }
            _ => x.parts().into_iter().for_each(|p| self.homes(p, home, out)),
        }
    }

    /// Every aggregate behind a number, with the entity whose rows it counts.
    pub fn leaves(&self, x: &'a X, home: Option<&'a Entity>, out: &mut Vec<(&'a Entity, &'a X)>) {
        match &x.e {
            E::Path(p) if p.len() == 1 => {
                if let Some(m) = self.p.measure(&p[0]) {
                    self.leaves(&m.expr, self.p.entity(&m.entity).or(home), out);
                }
            }
            E::Call(c) if c.per.is_none() && c.gathers() => out.extend(home.map(|h| (h, x))),
            _ => x.parts().into_iter().for_each(|p| self.leaves(p, home, out)),
        }
    }

    /// The same, with the names after `by` that are one value for the rows that are added or compared; none: all of them are.
    fn within(&self, x: &'a X, home: Option<&'a Entity>, q: &Question, over: Option<BTreeSet<usize>>, out: &mut Vec<(&'a Entity, &'a X, Option<BTreeSet<usize>>)>) {
        match &x.e {
            E::Path(p) if p.len() == 1 => {
                if let Some(m) = self.p.measure(&p[0]) {
                    self.within(&m.expr, self.p.entity(&m.entity).or(home), q, over, out);
                }
            }
            E::Call(c) if c.of_groups() && matches!(c.name.as_str(), "total" | "rank") => {
                let per: Vec<String> = c.per.iter().flat_map(|p| &p.0).filter_map(|p| if let E::Path(n) = &p.e { Some(n.join(".")) } else { None }).collect();
                let some = q.by.iter().enumerate().filter(|(i, d)| per.contains(&d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, *i)))).map(|(i, _)| i).collect();
                c.args.iter().for_each(|a| self.within(a, home, q, Some(BTreeSet::clone(&some)), out));
            }
            E::Call(c) if c.per.is_none() && !c.of_groups() && c.gathers() => out.extend(home.map(|h| (h, x, over))),
            _ => x.parts().into_iter().for_each(|p| self.within(p, home, q, over.clone(), out)),
        }
    }

    pub fn question(&mut self, q: &'a Question) -> Result<()> {
        let root = self.root(q)?;
        if let Some(name) = &q.each {
            let e = root.expect("found");
            for i in self.listed_items(q, e) {
                if let E::Path(p) = &i.expr.e
                    && p.len() == 1
                    && self.own(e, &p[0]).is_none()
                    && self.p.measure(&p[0]).is_some()
                {
                    return Err(Fault::new(i.expr.span, format!("`{}` is a number over many rows, `of each {name}` lists single rows", p[0])).rule("one-value"));
                }
                let mut there = self.counted_have(e);
                if let Some(f) = &q.only {
                    there.extend(self.sure(f, e, false));
                }
                let before = std::mem::replace(&mut self.there, there);
                let r = self.value(kept(i.expr), e);
                self.there = before;
                r?;
            }
            if let Some(f) = &q.only {
                self.truth(f, e)?;
            }
            return if q.by.is_empty() { Ok(()) } else { Err(Fault::new(q.span, "`of each` lists rows, `by` groups them: say one of them")) };
        }
        let mut leaves = vec![];
        for i in q.items.iter().map(|i| &i.expr).chain(&q.having) {
            self.number(i, None)?;
            self.within(i, None, q, None, &mut leaves);
            self.coarser(i, q)?;
        }
        self.gap(q)?;
        for (home, x, within) in leaves {
            // what is one value within a group, seen from these rows
            let mut fixed: BTreeSet<String> = BTreeSet::new();
            let mut names: BTreeSet<String> = BTreeSet::new();
            // `counts when team is not null`, or `where`: the rows without one are not in the question
            let mut there = self.counted_have(home);
            if let Some(f) = &q.only {
                let placed = kept(self.place(f, home, root)?);
                there.extend(self.sure(placed, home, false));
            }
            for (n, d) in q.by.iter().enumerate() {
                let placed = kept(self.place(&d.expr, home, root)?);
                let before = std::mem::replace(&mut self.there, there.clone());
                let i = self.value(placed, home);
                self.there = before;
                let i = i?;
                if let Some((link, _)) = i.gaps.iter().find(|g| g.1 != Absent::Empty && (g.1 != Absent::Missing || !there.contains(g))) {
                    return Err(missing(d.expr.span, link, "all rows without a partner would fall into one nameless group"));
                }
                if within.as_ref().is_some_and(|w| !w.contains(&n)) {
                    continue; // `per month`: the total goes over all values of the other names
                }
                if let E::Path(p) = &placed.e {
                    fixed.insert(format!("@{}.{}", home.name, p.join(".")));
                    names.insert(p.join("."));
                }
            }
            if let Some(f) = &q.only {
                let placed = kept(self.place(f, home, root)?);
                self.truth(placed, home)?;
                constants(placed, &home.name, &mut fixed);
            }
            let E::Call(c) = &x.e else { continue };
            let i = self.aggregate(c, home, false)?;
            let one = home.key.iter().all(|k| names.contains(k));
            if let Some(u) = i.unit.keys().find(|u| u.starts_with('@') && !fixed.contains(*u) && !one) {
                let n = u.split_once('.').map_or("currency", |u| u.1);
                return Err(Fault::new(x.span, format!("this {} amounts in different units: {}", if within.is_some() { "adds or compares" } else { "adds" }, unit_name(&i.unit)))
                    .rule("currency")
                    .why("10 dollars and 10 crowns are not 20 of anything")
                    .fix(if within.is_some() { format!("stay within one: `per {n}`") } else { format!("split by it: `by ..., {n}`") })
                    .fix("or convert every row first, with a rate"));
            }
        }
        Ok(())
    }

    /// Whoever reads a number that waits must be able to see that it does.
    fn gap(&mut self, q: &'a Question) -> Result<()> {
        let mut told = BTreeSet::new();
        for i in &q.items {
            if let E::Call(c) = &i.expr.e
                && c.name == "waiting"
                && let Some(a) = c.args.first()
            {
                self.waits_for(a, None, &mut told)?;
            }
        }
        for i in q.items.iter().map(|i| &i.expr).chain(&q.having) {
            let mut links = BTreeSet::new();
            self.waits_for(i, None, &mut links)?;
            if let Some(l) = links.difference(&told).next() {
                let (n, link) = (bare(i), l.rsplit('.').next().unwrap_or(l));
                return Err(Fault::new(i.span, format!("`{n}` leaves out the rows that wait for their `{link}`, and nobody would see it"))
                    .rule("gap")
                    .why("a number that is not complete yet looks like any other number")
                    .fix(format!("show how many wait: add `waiting({n}) as waiting`"))
                    .fix(format!("or show nothing until all is known: `complete({n})`")));
            }
        }
        // a place, a share, a running total: they hang on rows of other groups, and those may wait while nothing waits here
        let mut calls = vec![];
        q.items.iter().map(|i| &i.expr).chain(&q.having).for_each(|x| of_others(x, &mut calls));
        let shape = |c: &Call| {
            let per = c.per.iter().flat_map(|p| &p.0).map(|p| canon(p)).collect::<Vec<_>>().join(",");
            (if c.name == "rank" { "total".to_string() } else { c.name.clone() }, per, c.args.iter().skip(1).map(canon).collect::<Vec<_>>().join(","))
        };
        let mut told = vec![];
        let mut needed = vec![];
        for (x, c) in calls {
            let mut links = BTreeSet::new();
            let Some(a) = c.args.first() else { continue };
            if let E::Call(w) = &a.e
                && w.name == "waiting"
                && let Some(b) = w.args.first()
            {
                self.waits_for(b, None, &mut links)?;
                told.push((shape(c), links));
            } else {
                self.waits_for(a, None, &mut links)?;
                needed.push((x, c, a, links));
            }
        }
        for (x, c, a, links) in needed {
            let mut open = links.clone();
            told.iter().filter(|t| t.0 == shape(c)).for_each(|t| open.retain(|l| !t.1.contains(l)));
            let Some(l) = open.first() else { continue };
            let (n, link) = (bare(a), l.rsplit('.').next().unwrap_or(l));
            let per = c.per.iter().flat_map(|p| &p.0).map(bare).collect::<Vec<_>>();
            let per = if per.len() > 1 { format!(" per ({})", per.join(", ")) } else { per.first().map(|p| format!(" per {p}")).unwrap_or_default() };
            let more = c.args.get(1).map(|a| format!(", {}", bare(a))).unwrap_or_default();
            let same = if matches!(c.name.as_str(), "rank" | "total") { format!("waiting({n}){per}") } else { format!("{}(waiting({n}){more}){per}", c.name) };
            let said = if c.name == "total" { format!("{n}{per}") } else { format!("{}({n}{more}){per}", c.name) };
            return Err(Fault::new(x.span, format!("`{said}` hangs on other rows of the table, and those may wait for their `{link}` where nothing waits in this one"))
                .rule("gap")
                .why("the first place, or a share of 60 %, is wrong as long as a rival is not complete, and nobody would see it")
                .fix(format!("show how many wait there: add `{same} as others_waiting`"))
                .fix(format!("or show nothing until all of them are known: `complete({n})` in the place of `{n}`")));
        }
        Ok(())
    }

    /// The dimension that is a day, week, month, quarter or year, with its word.
    pub fn time_dim(q: &Question) -> Option<(usize, String)> {
        q.by.iter().enumerate().find_map(|(i, d)| {
            let word = match &d.expr.e {
                E::Path(p) if p.len() == 1 => p[0].clone(),
                E::Path(p) if p.last().is_some_and(|n| n == "day") => "day".into(),
                E::Call(c) => c.name.clone(),
                _ => return None,
            };
            matches!(word.as_str(), "day" | "week" | "month" | "quarter" | "year").then_some((i, word))
        })
    }

    /// `per month`: a dimension of the question, or a longer time than its own.
    fn coarser(&self, x: &X, q: &Question) -> Result<()> {
        if let E::Call(c) = &x.e
            && c.of_groups()
        {
            let time = Self::time_dim(q);
            if matches!(c.name.as_str(), "previous" | "running" | "trailing") && time.is_none() {
                return Err(Fault::new(x.span, format!("`{}` needs an order in time", c.name)).fix("split by `day`, `week`, `month`, `quarter` or `year`"));
            }
            if c.name == "trailing" && (!time.as_ref().is_some_and(|t| t.1 == "day") || !matches!(c.args.get(1).map(|a| &a.e), Some(E::Num(_)))) {
                return Err(Fault::new(x.span, "`trailing(number, 7)` counts days back: it needs `by day` and a number of days"));
            }
            let names: Vec<String> = q.by.iter().enumerate().map(|(i, d)| d.name.clone().unwrap_or_else(|| crate::sql::said(&d.expr, i))).collect();
            for p in c.per.iter().flat_map(|p| &p.0) {
                let E::Path(n) = &p.e else { continue };
                let n = n.join(".");
                let longer = |of: &str| match of {
                    "day" => ["week", "month", "quarter", "year"].contains(&n.as_str()),
                    "month" => ["quarter", "year"].contains(&n.as_str()),
                    "quarter" => n == "year",
                    _ => false,
                };
                if n != "all" && !names.contains(&n) && !time.as_ref().is_some_and(|t| longer(&t.1)) {
                    return Err(Fault::new(p.span, format!("the groups are not split by `{n}`")).rule("one-value").fix(format!("after `per` stands one of {}, a longer time, or `all`", names.join(", "))));
                }
            }
        }
        x.parts().into_iter().try_for_each(|y| self.coarser(y, q))
    }
}

/// As text, without the outer parentheses.
fn bare(x: &X) -> String {
    let s = crate::show::show(x);
    let mut depth = 0;
    let whole = s.starts_with('(') && s.char_indices().all(|(i, c)| { depth += i32::from(c == '(') - i32::from(c == ')'); depth > 0 || i + 1 == s.len() });
    if whole { s[1..s.len() - 1].to_string() } else { s }
}

fn join_sum(a: &Info, b: &Info) -> Sum {
    match (&a.sum, &b.sum) {
        _ if a.ty == Ty::Null => b.sum.clone(),
        _ if b.ty == Ty::Null => a.sum.clone(),
        (Sum::Free, s) | (s, Sum::Free) => s.clone(),
        (Sum::Flow(x), Sum::Flow(y)) => Sum::Flow(x.union(y).cloned().collect()),
        (Sum::Rate(x), _) | (_, Sum::Rate(x)) => Sum::Rate(x),
        (l @ Sum::Level(..), _) | (_, l @ Sum::Level(..)) => l.clone(),
    }
}

fn wider(a: Ty, b: Ty) -> Ty {
    match (a, b) {
        (Ty::Unknown, _) | (_, Ty::Unknown) => Ty::Unknown,
        (Ty::Null, t) | (t, Ty::Null) => t,
        (Ty::Float, _) | (_, Ty::Float) => Ty::Float,
        (Ty::Dec, _) | (_, Ty::Dec) => Ty::Dec,
        _ => a,
    }
}

/// `opened_at time = click.f(x)`: a type that nobody could know is a promise, a known one has to be right.
fn said_type(span: Span, name: &str, ty: &str, i: Info) -> Result<Info> {
    let said = Ty::parse(ty);
    if !matches!(i.ty, Ty::Unknown | Ty::Null) && i.ty != said {
        return Err(Fault::new(span, format!("`{name}` is said to be {ty}, but it is {}", i.ty.name())).fix(if said == Ty::Unknown { "a function of the engine makes it so".to_string() } else { format!("change it: `{ty}(...)`") }));
    }
    Ok(Info { ty: said, ..i })
}

fn missing(span: Span, link: &str, why: &str) -> Fault {
    let link = link.rsplit('.').next().unwrap_or(link);
    Fault::new(span, format!("`{link}` may be missing here"))
        .rule("missing")
        .why(why)
        .fix(format!("ask only for those that have one: `... where {link} is not null`; or say it once, in `counts when`"))
        .fix("a text: `... else 'unknown'`; what adds up: `... else 0`")
}

fn repeated(span: Span, owner: &str, counted: &str) -> Fault {
    Fault::new(span, format!("this contains a value of `{owner}`, and one `{owner}` has many `{counted}`"))
        .rule("repeated")
        .why(format!("the sum would count it once for every `{counted}`"))
        .fix(format!("if it is an amount of the {owner}: define the number in `each {owner}`"))
        .fix("if it is a price or a rate: say so where it is described, for example `[EUR/piece]`")
        .fix(format!("if every {counted} has it in full: `[EUR/{counted}]`"))
}

/// `payment`, or `such payment` where only some of them are asked: what stands behind the zero says which.
fn over(name: &str, only: Option<&X>) -> String {
    only.map_or(name.to_string(), |f| format!("such {name}\u{0}{}", crate::show::canon(f)))
}

fn last_name(link: &str) -> &str {
    if let Some((name, _)) = link.split_once('\u{0}') {
        return name;
    }
    link.rsplit('.').next().unwrap_or(link)
}

/// It says the same for every row.
fn constant(x: &X) -> bool {
    match &x.e {
        E::Path(p) => p == &["now"],
        E::Call(c) if !c.text.is_empty() || c.gathers() => false,
        _ => x.parts().into_iter().all(constant),
    }
}

/// `day between a and b` somewhere among the conditions.
pub fn days_between(x: &X) -> Option<(&X, &X)> {
    match &x.e {
        E::Bin("and", a, b) => days_between(a).or_else(|| days_between(b)),
        E::Between(d, a, b) if matches!(&d.e, E::Path(p) if p == &["day"]) => Some((a, b)),
        _ => None,
    }
}

/// Replace every path by an expression.
fn place_paths(x: &X, f: &mut dyn FnMut(&[String]) -> X) -> X {
    // paths first become unique marks, then the marks become expressions
    let marks: std::cell::RefCell<Vec<Vec<String>>> = std::cell::RefCell::new(vec![]);
    let marked = map_paths(x, &|p| {
        let mut m = marks.borrow_mut();
        m.push(p.to_vec());
        vec![format!("#{}", m.len() - 1)]
    });
    let new: Vec<X> = marks.into_inner().iter().map(|p| f(p)).collect();
    fill(&marked, &new)
}

fn fill(x: &X, new: &[X]) -> X {
    let go = |x: &X| fill(x, new);
    let bx = |x: &X| Box::new(fill(x, new));
    let e = match &x.e {
        E::Path(p) => match p.first().and_then(|n| n.strip_prefix('#')).and_then(|n| n.parse::<usize>().ok()) {
            Some(i) => return new[i].clone(),
            None => E::Path(p.clone()),
        },
        E::Not(a) => E::Not(bx(a)),
        E::Neg(a) => E::Neg(bx(a)),
        E::Bin(o, a, b) => E::Bin(o, bx(a), bx(b)),
        E::Else(a, b) => E::Else(bx(a), bx(b)),
        E::Until(a, d, b, t) => E::Until(bx(a), d.clone(), bx(b), bx(t)),
        E::Case(w, o) => E::Case(w.iter().map(|(c, v)| (go(c), go(v))).collect(), o.as_ref().map(|o| bx(o))),
        E::In(a, l, n, r) => E::In(bx(a), l.iter().map(go).collect(), *n, r.clone()),
        E::Between(a, b, c) => E::Between(bx(a), bx(b), bx(c)),
        E::IsNull(a, n) => E::IsNull(bx(a), *n),
        E::Like(a, b, n) => E::Like(bx(a), bx(b), *n),
        E::Call(c) => E::Call(Box::new(Call {
            args: c.args.iter().map(go).collect(),
            filter: c.filter.as_ref().map(go),
            at_last: c.at_last.as_ref().map(|(t, p)| (go(t), p.iter().map(go).collect())),
            per: c.per.as_ref().map(|(p, o)| (p.iter().map(go).collect(), o.iter().map(|(x, d)| (go(x), *d)).collect())),
            ..(**c).clone()
        })),
        other => other.clone(),
    };
    X { e, span: x.span }
}

/// `where currency = 'EUR'` fixes the currency.
fn constants(x: &X, root: &str, out: &mut BTreeSet<String>) {
    match &x.e {
        E::Bin("and", a, b) => {
            constants(a, root, out);
            constants(b, root, out);
        }
        E::Bin("=", a, b) => {
            for (p, v) in [(a, b), (b, a)] {
                if let (E::Path(p), E::Text(_)) = (&p.e, &v.e) {
                    out.insert(format!("@{root}.{}", p.join(".")));
                }
            }
        }
        _ => (),
    }
}

pub fn first_name(x: &X) -> Option<String> {
    match &x.e {
        E::Path(p) => p.first().cloned(),
        _ => x.parts().into_iter().find_map(first_name),
    }
}

/// `line.cost` seen from inside `line` is `cost`.
pub fn without(x: &X, entity: &str) -> X {
    map_paths(x, &|p| if p.first().is_some_and(|f| f == entity) { p[1..].to_vec() } else { p.to_vec() })
}

pub fn map_paths(x: &X, f: &dyn Fn(&[String]) -> Vec<String>) -> X {
    let go = |x: &X| map_paths(x, f);
    let bx = |x: &X| Box::new(map_paths(x, f));
    let e = match &x.e {
        E::Path(p) => E::Path(f(p)),
        E::Not(a) => E::Not(bx(a)),
        E::Neg(a) => E::Neg(bx(a)),
        E::Bin(o, a, b) => E::Bin(o, bx(a), bx(b)),
        E::Else(a, b) => E::Else(bx(a), bx(b)),
        E::Until(a, d, b, t) => E::Until(bx(a), d.clone(), bx(b), bx(t)),
        E::Case(w, o) => E::Case(w.iter().map(|(c, v)| (go(c), go(v))).collect(), o.as_ref().map(|o| bx(o))),
        E::In(a, l, n, r) => E::In(bx(a), l.iter().map(go).collect(), *n, r.clone()),
        E::Between(a, b, c) => E::Between(bx(a), bx(b), bx(c)),
        E::IsNull(a, n) => E::IsNull(bx(a), *n),
        E::Like(a, b, n) => E::Like(bx(a), bx(b), *n),
        E::Call(c) => E::Call(Box::new(Call {
            args: c.args.iter().map(go).collect(),
            filter: c.filter.as_ref().map(go),
            at_last: c.at_last.as_ref().map(|(t, p)| (go(t), p.iter().map(go).collect())),
            per: c.per.as_ref().map(|(p, o)| (p.iter().map(go).collect(), o.iter().map(|(x, d)| (go(x), *d)).collect())),
            ..(**c).clone()
        })),
        other => other.clone(),
    };
    X { e, span: x.span }
}
