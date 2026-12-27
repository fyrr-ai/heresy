//! Proofs. What a program says becomes a formula over every possible database, and a solver looks for one on which the claim
//! is false. If there is none, the claim is proven and nobody has to try anything.
//!
//! A database is a set of functions: the amount of an order is a function of the key of the order, and so is whether there is
//! such an order at all. The promises about the sources (keys, `or null`, closed lists, required partners, `require`) are what
//! is known about these functions, because no refresh goes on without them. A sum is a function of its group; that two sums are
//! equal follows from one row: they are equal for every database exactly when each single row adds the same to both.
//!
//! A number that is shown is exact here, floats too: a proof speaks of arithmetic and not of the last digit of a float. Where
//! a float decides something - a comparison, a rounding, a group - the last digit decides, so there a number is what the
//! engine makes of it: the same steps on the same values give the same one, and nothing else is known. What this file has no
//! formula for it does not guess: it says why, and the tiny databases are asked instead.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::check::{Found, Ty, find, first_name, without, way};
use crate::formula::*;
use crate::show::{canon, fingerprint};
use crate::sql::{Gen, said};

/// Err: why nothing can be said.
type Res<T> = std::result::Result<T, String>;

/// A value: `v` means nothing where `none` is true.
#[derive(Clone, Debug)]
struct V {
    v: String,
    none: String,
    ty: Ty,
    /// the sums in it, each times a number, as long as it only adds them up
    lin: Vec<(String, usize)>,
    /// what the engine holds instead: a float after some steps
    held: Option<String>,
}

impl V {
    fn new(v: impl Into<String>, ty: Ty) -> V {
        V { v: v.into(), none: "false".into(), ty, lin: vec![], held: None }
    }
    /// What stands in a cell: a float there is what the engine holds.
    fn cell(v: impl Into<String>, ty: Ty) -> V {
        let v = V::new(v, ty);
        V { held: (ty == Ty::Float).then(|| v.v.clone()), ..v }
    }
    fn or_none(self, none: String) -> V {
        V { none: or([self.none, none]), ..self }
    }
    /// A condition holds where it is true, not where it is unknown.
    fn holds(&self) -> String {
        and([not(&self.none), self.v.clone()])
    }
}

/// One row of a thing, found by its key.
#[derive(Clone)]
struct Row {
    base: String,
    keys: Vec<V>,
    nullable: Vec<bool>,
    there: String,
    /// how many links away from where the question began
    depth: usize,
}

impl Row {
    fn args(&self) -> Vec<String> {
        self.keys.iter().zip(&self.nullable).flat_map(|(v, n)| if *n { vec![ite(&v.none, empty(v.ty), &v.v), v.none.clone()] } else { vec![v.v.clone()] }).collect()
    }
    fn sorts(&self) -> String {
        self.keys.iter().zip(&self.nullable).map(|(v, n)| format!("{}{}", sort(v.ty), if *n { " Bool" } else { "" })).collect::<Vec<_>>().join(" ")
    }
}

/// One group of a question.
#[derive(Clone)]
struct Group<'a> {
    only: Option<X>,
    root: Option<&'a Entity>,
    home: Option<&'a Entity>,
    /// the names after `by`, what is written there, and which one of its values this group has
    by: Vec<(String, X, V)>,
    /// the one of them that is a time
    time: Option<(usize, String)>,
}

#[derive(Clone)]
enum At<'a> {
    Row(usize, &'a Entity, Row),
    Group(usize, Group<'a>),
}

/// A sum over rows of `home`: which rows, what each of them adds, and which total is asked for.
#[derive(Clone)]
struct Use<'a> {
    side: usize,
    home: &'a Entity,
    /// the thing that asks for its own parts, or nothing
    whole: &'a str,
    /// none: every row is one
    arg: Option<X>,
    /// a row where one of these is missing adds nothing
    known: Vec<X>,
    when: Vec<X>,
    per: Vec<X>,
    at: Vec<V>,
    term: String,
    ty: Ty,
}

/// One value of many rows that is no sum: which rows, and what is asked of them.
struct Many<'a> {
    side: usize,
    home: &'a Entity,
    whole: &'a str,
    name: String,
    known: Vec<X>,
    when: Vec<X>,
    /// arguments, what groups them, what sorts them
    parts: Vec<X>,
}

/// From a row up to the rows that a total counts: conditions on every step, and what the amount is multiplied with.
#[derive(Clone)]
struct Step<'a> {
    e: &'a Entity,
    /// the thing above that asks for its own parts
    whole: &'a str,
    up: Option<&'a Link>,
    when: Vec<X>,
    known: Vec<X>,
    factors: Vec<X>,
}

/// One question to the solver, as it grows.
#[derive(Default)]
struct Ask<'a> {
    decls: BTreeMap<String, String>,
    facts: Vec<String>,
    told: BTreeSet<String>,
    uses: Vec<Use<'a>>,
    /// sums that stand together
    parts: Vec<Vec<(String, usize)>>,
    /// function of the calendar, what it was asked, what it said
    calendar: Vec<(String, String, String)>,
    dates: BTreeSet<i64>,
    texts: BTreeSet<String>,
    /// promises are being told: their sums are no part of the claim
    quiet: usize,
}

fn sort(ty: Ty) -> &'static str {
    match ty {
        Ty::Int | Ty::Date | Ty::Time | Ty::Null => "Int",
        Ty::Dec | Ty::Float | Ty::Text => "Real",
        Ty::Bool => "Bool",
        Ty::Unknown => "U",
    }
}

fn empty(ty: Ty) -> &'static str {
    match sort(ty) {
        "Int" => "0",
        "Real" => "0.0",
        "Bool" => "false",
        _ => "|nothing|",
    }
}

fn numeric(ty: Ty) -> bool {
    matches!(ty, Ty::Int | Ty::Dec | Ty::Float)
}

/// All digits of the float that is nearest to a written number.
fn nearest(n: f64) -> String {
    let t = format!("{n:.80}");
    let t = t.trim_end_matches('0');
    number(&if t.ends_with('.') { format!("{t}0") } else { t.to_string() }, false)
}

/// Days since 1970-01-01.
fn day_number(d: &str) -> Option<i64> {
    let n: Vec<i64> = d.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [y, m, d] = n[..] else { return None };
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1 - 719_468)
}

/// The first day of the month, quarter or year of a day.
fn begin(word: &str, day: i64) -> i64 {
    let d = crate::world::moved("1970-01-01", day);
    let m: i64 = d[5..7].parse().unwrap_or(1);
    let m = match word {
        "month" => m,
        "quarter" => (m - 1) / 3 * 3 + 1,
        _ => 1,
    };
    day_number(&format!("{}-{m:02}-01", &d[..4])).unwrap_or(day)
}

const A_DAY: &str = "86400000000";

/// Cut towards zero.
fn cut(x: &str) -> String {
    format!("(ite (>= {x} 0.0) (to_int {x}) (- (to_int (- {x}))))")
}

impl<'a> Ask<'a> {
    fn declare(&mut self, f: &str, args: &str, out: &str) {
        self.decls.entry(f.into()).or_insert_with(|| format!("({args}) {out}"));
    }
    fn call(&mut self, f: &str, args: &[String], sorts: &str, out: &str) -> String {
        self.declare(f, sorts, out);
        apply(f, args)
    }
    fn fact(&mut self, f: String) {
        if f != "true" && self.told.insert(f.clone()) {
            self.facts.push(f);
        }
    }
    /// The empty text is 0 and every other one is larger, in the order of the alphabet.
    fn text(&mut self, t: &str) -> String {
        if t.is_empty() {
            return "0.0".into();
        }
        self.texts.insert(t.into());
        text_name(t)
    }
    /// What is there of a value, as an argument: two missing values are the same.
    fn plain(&mut self, v: &V) -> [String; 2] {
        if v.ty == Ty::Unknown {
            self.declare("|nothing|", "", "U");
        }
        [ite(&v.none, empty(v.ty), v.held.as_ref().unwrap_or(&v.v)), v.none.clone()]
    }
    /// The float that the engine takes for this number.
    fn float(&mut self, v: &V) -> Res<String> {
        if let Some(h) = &v.held {
            return Ok(h.clone());
        }
        if let Some(n) = numeral(&v.v) {
            return Ok(nearest(n));
        }
        let x = self.to(v, Ty::Float)?;
        Ok(if v.none == "true" || v.ty == Ty::Null { x } else { self.call("|as float|", &[x], "Real", "Real") })
    }
    /// One step of the engine with floats.
    fn step(&mut self, op: &str, all: &[&V]) -> Res<Option<String>> {
        let args = all.iter().map(|v| self.float(v)).collect::<Res<Vec<_>>>()?;
        Ok(Some(self.call(&format!("|float {op}|"), &args, &vec!["Real"; args.len()].join(" "), "Real")))
    }
    /// The value as the engine sees it, where it decides something.
    fn seen(&mut self, v: &V, ty: Ty) -> Res<String> {
        if v.held.is_some() && matches!(ty, Ty::Dec | Ty::Float) { self.float(v) } else { self.to(v, ty) }
    }
    /// A function that nobody knows anything about, but that it is one.
    fn unknown(&mut self, name: &str, args: &[V], out: Ty, may_miss: bool) -> V {
        let sorts: Vec<&str> = args.iter().flat_map(|v| [sort(v.ty), "Bool"]).collect();
        let sorts = sorts.join(" ");
        let list: Vec<String> = args.iter().flat_map(|v| self.plain(v)).collect();
        let name = format!("{name} {sorts}").replace(['|', '\\'], "!");
        let v = self.call(&format!("|{name}|"), &list, &sorts, sort(out));
        let none = if may_miss { self.call(&format!("|no {name}|"), &list, &sorts, "Bool") } else { "false".into() };
        if out == Ty::Text {
            self.fact(format!("(>= {v} 0.0)"));
        }
        V { none, ..V::cell(v, out) }
    }
    fn close(&mut self, all: &[&V]) {
        for v in all {
            if self.quiet == 0 && !v.lin.is_empty() && !self.parts.contains(&v.lin) {
                self.parts.push(v.lin.clone());
            }
        }
    }
    /// The value as one of another type.
    fn to(&mut self, v: &V, ty: Ty) -> Res<String> {
        if v.none == "true" || v.ty == Ty::Null {
            if ty == Ty::Unknown {
                self.declare("|nothing|", "", "U");
            }
            return Ok(empty(ty).into());
        }
        let real = |t: Ty| matches!(t, Ty::Dec | Ty::Float);
        Ok(match (v.ty, ty) {
            (a, b) if a == b || real(a) && real(b) => v.v.clone(),
            (Ty::Int, b) if real(b) => numeral(&v.v).map_or_else(|| format!("(to_real {})", v.v), |_| number(&v.v.replace("(- ", "-").replace(')', ""), false)),
            (Ty::Date, Ty::Time) => format!("(* {A_DAY} {})", v.v),
            (Ty::Unknown, b) => self.call(&format!("|as {}|", b.name()), std::slice::from_ref(&v.v), "U", sort(b)),
            (a, Ty::Unknown) => self.call(&format!("|of {}|", a.name()), std::slice::from_ref(v.held.as_ref().unwrap_or(&v.v)), sort(a), "U"),
            (a, b) => return Err(format!("a {} stands beside a {}", a.name(), b.name())),
        })
    }
    fn script(&self, goal: Option<&str>) -> String {
        let mut s: String = self.decls.iter().map(|(f, t)| format!("(declare-fun {f} {t})\n")).collect();
        let mut before = "0.0".to_string();
        for t in &self.texts {
            let n = text_name(t);
            s += &format!("(declare-fun {n} () Real)\n(assert (< {before} {n}))\n");
            before = n;
        }
        for f in self.facts.iter().chain(&self.calendar_facts()) {
            s += &format!("(assert {f})\n");
        }
        s + &goal.map(|g| format!("(assert {})\n", not(g))).unwrap_or_default()
    }
    /// A later day has no earlier month, and the 24th of December lies in the month that begins on the first.
    fn calendar_facts(&self) -> Vec<String> {
        let mut out = vec![];
        for (i, (f, a, r)) in self.calendar.iter().enumerate() {
            for (_, b, s) in self.calendar.iter().take(i).filter(|c| c.0 == *f).take(12) {
                out.push(format!("(=> (<= {a} {b}) (<= {r} {s}))"));
                out.push(format!("(=> (<= {b} {a}) (<= {s} {r}))"));
            }
            for d in self.dates.iter().filter(|_| matches!(f.as_str(), "month" | "quarter" | "year")) {
                let (d, b) = (number(&d.to_string(), true), number(&begin(f, *d).to_string(), true));
                out.push(format!("(=> (<= {d} {a}) (<= {b} {r}))"));
                out.push(format!("(=> (>= {d} {a}) (>= {b} {r}))"));
            }
        }
        out
    }
}

fn text_name(t: &str) -> String {
    if t.contains(['|', '\\', '\n']) { format!("|'#{}'|", fingerprint(t)) } else { format!("|'{t}'|") }
}

pub enum Proof {
    /// for every database that keeps the promises
    Proven,
    /// why not; it can be true all the same
    Open(String),
}

pub struct Prover<'g, 'a> {
    /// the programs; the last one makes the promises
    sides: Vec<&'g Gen<'a>>,
    solver: Solver,
    many: Vec<Many<'a>>,
    /// numbers that were asked for whole groups
    numbers: Vec<(usize, Group<'a>, X)>,
    known: BTreeMap<String, usize>,
    /// things of the last program by what their rows are
    twins: Vec<(String, &'a Entity)>,
    /// for a rule about numbers: is a sum nothing (`=`), which of two is the larger one (`<=`)?
    beside: Option<&'static str>,
    /// this comparison is one of exact numbers
    exactly: usize,
    depth: usize,
    fresh: usize,
}

impl<'g, 'a> Prover<'g, 'a> {
    /// Nothing without a solver on this machine.
    pub fn new(sides: Vec<&'g Gen<'a>>) -> Option<Prover<'g, 'a>> {
        let mut p = Prover { sides, solver: Solver::start()?, many: vec![], numbers: vec![], known: BTreeMap::new(), twins: vec![], beside: None, exactly: 0, depth: 0, fresh: 0 };
        let last = p.sides.len() - 1;
        p.twins = p.sides[last].p.entities.iter().map(|e| (p.base(last, e), e)).collect();
        Some(p)
    }

    // ---- rows ----

    /// What its rows are, whatever it is called: two things with one base have the same row for the same key.
    fn base(&self, side: usize, e: &'a Entity) -> String {
        let g = self.sides[side];
        let from = match &e.from {
            From::Source { name, latest, only } => {
                // a key that is one only among some rows of the source says nothing about the others
                let alone = latest.is_some() || only.is_none() || g.p.source(name).is_some_and(|s| !s.key.is_empty() && s.key.iter().all(|k| e.key.contains(k)));
                format!("{name} latest {latest:?} {}", only.as_ref().filter(|_| !alone).map(|o| g.meaning(o, e)).unwrap_or_default())
            }
            From::Pair { a, b, .. } => format!("pair {} {}", self.base(side, g.entity(a)), if b == "day" { "day".into() } else { self.base(side, g.entity(b)) }),
            From::Sql { own, .. } => format!("sql {}", g.own_meaning(own)),
        };
        let keys: Vec<String> = self.keys(side, e).into_iter().zip(&e.key).map(|((ty, n), k)| format!("{k}:{}{n}", ty.name())).collect();
        let session: String = g.p.sessions.iter().map(Own::text).collect();
        fingerprint(&format!("{from} by {} {session}", keys.join(",")))
    }

    /// Types of the key, and whether a part of it may be missing.
    fn keys(&self, side: usize, e: &'a Entity) -> Vec<(Ty, bool)> {
        let all = crate::check::columns(self.sides[side].p, e);
        e.key.iter().map(|k| all.iter().find(|c| c.name == *k).map_or((Ty::Unknown, true), |c| (Ty::parse(&c.ty), c.optional))).collect()
    }

    /// Any row at all.
    fn any(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity) -> Vec<V> {
        self.fresh += 1;
        let n = self.fresh;
        self.keys(side, e).into_iter().enumerate().map(|(i, (ty, may))| {
            let (v, none) = (format!("|key {n}.{i}|"), format!("|no key {n}.{i}|"));
            k.declare(&v, "", sort(ty));
            if ty == Ty::Text {
                k.fact(format!("(>= {v} 0.0)"));
            }
            if may {
                k.declare(&none, "", "Bool");
            }
            V { none: if may { none } else { "false".into() }, ..V::cell(v, ty) }
        }).collect()
    }

    fn row(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, keys: Vec<V>, depth: usize) -> Res<Row> {
        let g = self.sides[side];
        let nullable = self.keys(side, e).into_iter().map(|t| t.1).collect();
        let mut r = Row { base: self.base(side, e), keys, nullable, there: "true".into(), depth };
        let known = |r: &Row, k: &mut Ask<'a>| k.call(&format!("|{} is there|", r.base), &r.args(), &r.sorts(), "Bool");
        r.there = match &e.from {
            From::Source { only, .. } => {
                let here = known(&r, k);
                match only {
                    Some(o) => and([here, self.value(k, &At::Row(side, e, r.clone()), o)?.holds()]),
                    None => here,
                }
            }
            From::Sql { .. } => known(&r, k),
            From::Pair { a, b, only } => {
                let mut all = vec![];
                for s in [a, b].into_iter().filter(|s| *s != "day") {
                    let (to, l) = (g.entity(s), e.link(s).expect("a side is a link"));
                    let p = self.partner(k, side, e, &r, l)?;
                    all.push(p.there.clone());
                    all.push(self.counts(k, side, to, &p)?);
                }
                all.push(self.value(k, &At::Row(side, e, r.clone()), only)?.holds());
                and(all)
            }
        };
        let last = self.sides.len() - 1;
        if side == last {
            self.promises(k, e, &r);
        } else {
            for t in self.twins.iter().filter(|t| t.0 == r.base).map(|t| t.1).collect::<Vec<_>>() {
                if k.told.insert(format!("twin {} {}", t.name, r.args().join(" "))) {
                    self.row(k, last, t, r.keys.clone(), depth)?;
                }
            }
        }
        Ok(r)
    }

    /// What the last program insists on, for this row. A promise that has no formula is not told: less can be proven then.
    fn promises(&mut self, k: &mut Ask<'a>, e: &'a Entity, r: &Row) {
        if r.depth > 2 || !k.told.insert(format!("promises {} {}", e.name, r.args().join(" "))) {
            return;
        }
        let side = self.sides.len() - 1;
        k.quiet += 1;
        for l in e.links.iter().filter(|l| l.absent == Absent::Never) {
            if let Ok(p) = self.partner(k, side, e, r, l) {
                k.fact(implies(&r.there, &p.there));
            }
        }
        for (x, _) in e.requires.iter().filter(|x| !x.0.moody()) {
            if let Ok(v) = self.value(k, &At::Row(side, e, r.clone()), x) {
                k.fact(implies(&r.there, &v.holds()));
            }
        }
        k.quiet -= 1;
    }

    fn counts(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row) -> Res<String> {
        self.counts_in(k, side, e, "", r)
    }

    fn counts_in(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, whole: &str, r: &Row) -> Res<String> {
        match self.sides[side].counted_in(e, whole) {
            Some(c) => Ok(self.value(k, &At::Row(side, e, r.clone()), &c)?.holds()),
            None => Ok("true".into()),
        }
    }

    /// The row that a link finds. Equal values find the same one.
    fn partner(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row, l: &'a Link) -> Res<Row> {
        let g = self.sides[side];
        let to = g.entity(&l.to);
        let (types, blanks): (Vec<Ty>, Vec<bool>) = {
            let all = crate::check::columns(g.p, to);
            (self.keys(side, to).into_iter().map(|t| t.0).collect(), to.key.iter().map(|n| all.iter().any(|c| c.name == *n && c.blank)).collect())
        };
        let here = At::Row(side, e, r.clone());
        let (mut keys, mut found) = (vec![], vec![]);
        for (x, (ty, blank)) in g.keys(l, l.span).iter().zip(types.iter().zip(&blanks)) {
            let v = self.value(k, &here, x)?;
            k.close(&[&v]);
            let t = k.seen(&v, *ty)?;
            found.push(not(&v.none));
            if *blank {
                found.push(not(&same(&t, "0.0")));
            }
            keys.push(V::cell(t, *ty));
        }
        if let Some(t) = &l.as_of {
            let v = self.value(k, &here, t)?;
            let ty = *types.last().ok_or("a partner without a key")?;
            if v.ty != ty {
                return Err(format!("`{}` is found as of a {} by a {}", l.name, v.ty.name(), ty.name()));
            }
            // the newest one of those that are there: which one that is hangs on nothing but these values
            let name = format!("{} as of", g.rows_meaning(to));
            let args: Vec<V> = keys.iter().cloned().chain([V { lin: vec![], ..v.clone() }]).collect();
            let last = k.unknown(&fingerprint(&name), &args, ty, false);
            found.push(not(&v.none));
            found.push(format!("(<= {} {})", last.v, v.v));
            if let Some(Some(days)) = l.oldest {
                found.push(format!("(<= (- {} {}) {})", v.v, last.v, if ty == Ty::Date { days.to_string() } else { format!("(* {days} {A_DAY})") }));
            }
            keys.push(last);
        }
        let mut p = self.row(k, side, to, keys, r.depth + 1)?;
        p.there = and(found.into_iter().chain([p.there]));
        Ok(p)
    }

    // ---- values ----

    fn value(&mut self, k: &mut Ask<'a>, here: &At<'a>, x: &X) -> Res<V> {
        let side = match here {
            At::Row(s, ..) | At::Group(s, _) => *s,
        };
        Ok(match &x.e {
            E::Num(n) => V::new(number(n, !n.contains('.')), if n.contains('.') { Ty::Dec } else { Ty::Int }),
            E::Text(t) => V::new(k.text(t), Ty::Text),
            E::Date(d) => {
                let n = day_number(d).ok_or("a day that is none")?;
                k.dates.insert(n);
                V::new(number(&n.to_string(), true), Ty::Date)
            }
            E::Bool(b) => V::new(b.to_string(), Ty::Bool),
            E::Null => V { none: "true".into(), ..V::new("0", Ty::Null) },
            E::Path(p) => match here {
                At::Row(_, e, r) => self.path(k, side, e, r, p)?,
                At::Group(_, g) => self.name(k, side, g, p)?,
            },
            E::Not(a) => {
                let a = self.truth(k, here, a)?;
                V { v: not(&a.v), ..a }
            }
            E::Neg(a) => {
                let a = self.value(k, here, a)?;
                self.scaled(k, a, "(- 1.0)")?
            }
            E::Bin("and", a, b) => {
                let (a, b) = (self.truth(k, here, a)?, self.truth(k, here, b)?);
                // false and unknown is false
                let none = or([and([a.none.clone(), or([b.none.clone(), b.v.clone()])]), and([b.none.clone(), or([a.none.clone(), a.v.clone()])])]);
                V { none, ..V::new(and([a.v, b.v]), Ty::Bool) }
            }
            E::Bin("or", a, b) => {
                let (a, b) = (self.truth(k, here, a)?, self.truth(k, here, b)?);
                let none = or([and([a.none.clone(), or([b.none.clone(), not(&b.v)])]), and([b.none.clone(), or([a.none.clone(), not(&a.v)])])]);
                V { none, ..V::new(or([a.v, b.v]), Ty::Bool) }
            }
            E::Bin(op, a, b) => {
                let (a, b) = (self.value(k, here, a)?, self.value(k, here, b)?);
                self.binary(k, op, a, b)?
            }
            E::Else(a, b) => {
                let a = self.value(k, here, a)?;
                if a.none == "false" {
                    return Ok(a);
                }
                let b = self.value(k, here, b)?;
                let c = a.none.clone();
                self.choice(k, &c, b, a)?
            }
            E::Until(a, d, b, t) => {
                let limit = X { e: E::Date(d.clone()), span: x.span };
                let (t, limit) = (self.value(k, here, t)?, self.value(k, here, &limit)?);
                let c = self.binary(k, "<", t, limit)?;
                let (a, b) = (self.value(k, here, a)?, self.value(k, here, b)?);
                self.choice(k, &c.holds(), a, b.or_none(c.none.clone()))?
            }
            E::Case(whens, other) => {
                let mut out = match other {
                    Some(o) => self.value(k, here, o)?,
                    None => V { none: "true".into(), ..V::new("0", Ty::Null) },
                };
                for (c, v) in whens.iter().rev() {
                    let c = self.truth(k, here, c)?;
                    let v = self.value(k, here, v)?;
                    // what nobody can answer gives no value
                    out = self.choice(k, &c.holds(), v, out.or_none(c.none.clone()))?;
                }
                out
            }
            E::In(a, list, no, _) => {
                let a = self.value(k, here, a)?;
                let mut all: Vec<V> = vec![];
                for b in list {
                    let b = self.value(k, here, b)?;
                    all.push(self.binary(k, "=", a.clone(), b)?);
                }
                // found, or missing, or neither
                let hit = or(all.iter().map(V::holds));
                let none = and([not(&hit), or(all.iter().map(|v| v.none.clone()))]);
                V { none, ..V::new(if *no { not(&hit) } else { hit }, Ty::Bool) }
            }
            E::Between(a, b, c) => {
                let a = self.value(k, here, a)?;
                let (b, c) = (self.value(k, here, b)?, self.value(k, here, c)?);
                let (lo, hi) = (self.binary(k, ">=", a.clone(), b)?, self.binary(k, "<=", a, c)?);
                let none = or([and([lo.none.clone(), or([hi.none.clone(), hi.v.clone()])]), and([hi.none.clone(), or([lo.none.clone(), lo.v.clone()])])]);
                V { none, ..V::new(and([lo.v, hi.v]), Ty::Bool) }
            }
            E::IsNull(a, no) => {
                let a = self.value(k, here, a)?;
                k.close(&[&a]);
                V::new(if *no { not(&a.none) } else { a.none }, Ty::Bool)
            }
            E::Like(a, b, no) => {
                let (a, b) = (self.value(k, here, a)?, self.value(k, here, b)?);
                let none = or([a.none.clone(), b.none.clone()]);
                let v = k.unknown("like", &[a, b], Ty::Bool, false).v;
                V { none, ..V::new(if *no { not(&v) } else { v }, Ty::Bool) }
            }
            E::Call(c) => match here {
                At::Row(_, e, r) => self.row_call(k, side, e, r, x, c)?,
                At::Group(_, g) => self.group_call(k, side, g, x, c)?,
            },
        })
    }

    fn truth(&mut self, k: &mut Ask<'a>, here: &At<'a>, x: &X) -> Res<V> {
        let v = self.value(k, here, x)?;
        let t = k.to(&v, Ty::Bool)?;
        Ok(V { v: t, ty: Ty::Bool, lin: vec![], ..v })
    }

    /// `a` where the condition holds, else `b`.
    fn choice(&mut self, k: &mut Ask<'a>, c: &str, a: V, b: V) -> Res<V> {
        if c == "true" {
            return Ok(a);
        }
        if c == "false" {
            return Ok(b);
        }
        k.close(&[&a, &b]);
        let ty = common(a.ty, b.ty)?;
        let (x, y) = (k.to(&a, ty)?, k.to(&b, ty)?);
        // where one of them is missing its value says nothing, so the other one may stand there
        let one = |x: String, y: String| if a.none == "true" { y } else if b.none == "true" { x } else { ite(c, &x, &y) };
        let held = if a.held.is_some() || b.held.is_some() { Some(one(k.float(&a)?, k.float(&b)?)) } else { None };
        Ok(V { none: ite(c, &a.none, &b.none), held, ..V::new(one(x, y), ty) })
    }

    /// Times a written number.
    fn scaled(&mut self, k: &mut Ask<'a>, a: V, by: &str) -> Res<V> {
        if a.ty == Ty::Null {
            return Ok(a);
        }
        if !numeric(a.ty) {
            return Ok(V { none: a.none.clone(), ..k.unknown(&format!("times {by}"), &[a], Ty::Unknown, false) });
        }
        let lin = a.lin.iter().map(|(c, i)| (if c == "1.0" { by.to_string() } else { format!("(* {by} {c})") }, *i)).collect();
        let v = match (by, a.ty) {
            ("(- 1.0)", _) => numeral(&a.v).map_or_else(|| format!("(- {})", a.v), |n| if n < 0.0 { a.v.trim_start_matches("(- ").trim_end_matches(')').to_string() } else { format!("(- {})", a.v) }),
            _ => format!("(* {by} {})", k.to(&a, Ty::Float)?),
        };
        // only the sign is turned: what has other factors gets its float from there
        let held = a.held.as_ref().map(|h| format!("(- {h})"));
        Ok(V { v, lin, held, ..a })
    }

    fn binary(&mut self, k: &mut Ask<'a>, op: &str, a: V, b: V) -> Res<V> {
        let none = or([a.none.clone(), b.none.clone()]);
        if matches!(op, "=" | "!=" | "<" | "<=" | ">" | ">=") {
            k.close(&[&a, &b]);
            if a.ty == Ty::Null || b.ty == Ty::Null {
                return Ok(V { none: "true".into(), ..V::new("false", Ty::Bool) });
            }
            let ty = common(a.ty, b.ty)?;
            let (x, y) = if (a.held.is_some() || b.held.is_some()) && self.exactly == 0 && numeric(ty) { (k.float(&a)?, k.float(&b)?) } else { (k.to(&a, ty)?, k.to(&b, ty)?) };
            let v = match (op, ty) {
                ("=", Ty::Unknown) => k.unknown("equal", &[V::new(x, ty), V::new(y, ty)], Ty::Bool, false).v,
                ("!=", Ty::Unknown) => not(&k.unknown("equal", &[V::new(x, ty), V::new(y, ty)], Ty::Bool, false).v),
                (_, Ty::Unknown) => k.unknown(op, &[V::new(x, ty), V::new(y, ty)], Ty::Bool, false).v,
                ("=", _) => same(&x, &y),
                ("!=", _) => not(&same(&x, &y)),
                (_, Ty::Bool) => return Err("which of true and false is larger?".into()),
                _ => format!("({op} {x} {y})"),
            };
            return Ok(V { none, ..V::new(v, Ty::Bool) });
        }
        if a.ty == Ty::Null || b.ty == Ty::Null {
            return Ok(V { none: "true".into(), ..V::new("0", Ty::Null) });
        }
        if op == "||" {
            return Ok(V { none, ..k.unknown("joined", &[a, b], Ty::Text, false) });
        }
        // days
        match (op, a.ty, b.ty) {
            ("-", Ty::Date, Ty::Date) => return Ok(V { none, ..V::new(format!("(- {} {})", a.v, b.v), Ty::Int) }),
            ("+" | "-", Ty::Date, Ty::Int) => return Ok(V { none, ..V::new(format!("({op} {} {})", a.v, b.v), Ty::Date) }),
            ("+", Ty::Int, Ty::Date) => return Ok(V { none, ..V::new(format!("(+ {} {})", a.v, b.v), Ty::Date) }),
            _ => (),
        }
        if !numeric(a.ty) || !numeric(b.ty) {
            if a.ty != Ty::Unknown && b.ty != Ty::Unknown {
                return Err(format!("`{op}` of a {} and a {}", a.ty.name(), b.ty.name()));
            }
            k.close(&[&a, &b]);
            return Ok(k.unknown(op, &[V { lin: vec![], ..a }, V { lin: vec![], ..b }], Ty::Unknown, true));
        }
        let ty = if op == "/" { Ty::Float } else { common(a.ty, b.ty)? };
        let held = if op == "/" || a.held.is_some() || b.held.is_some() { k.step(op, &[&a, &b])? } else { None };
        if let ("%", Some(h)) = (op, &held) {
            // what is left over jumps with the last digit
            k.close(&[&a, &b]);
            let zero = same(&k.float(&b)?, "0.0");
            return Ok(V { none: or([none, zero]), ..V::cell(h.clone(), Ty::Float) });
        }
        let (na, nb) = (numeral(&a.v), numeral(&b.v));
        if op == "*" && (na.is_some() || nb.is_some()) {
            let (n, v) = if na.is_some() { (&a, &b) } else { (&b, &a) };
            let by = k.to(n, Ty::Float)?;
            if ty == Ty::Int {
                let lin = self.scaled(k, v.clone(), &by)?.lin;
                return Ok(V { none, lin, ..V::new(format!("(* {} {})", a.v, b.v), ty) });
            }
            let v = V { v: k.to(v, Ty::Float)?, ty, ..v.clone() };
            return Ok(V { none, ty, held, ..self.scaled(k, v, &by)? });
        }
        let (x, y) = (k.to(&a, ty)?, k.to(&b, ty)?);
        Ok(match op {
            "+" | "-" => {
                let minus = if op == "-" { self.scaled(k, V { lin: b.lin.clone(), ..V::new("0.0", Ty::Float) }, "(- 1.0)")?.lin } else { b.lin.clone() };
                V { none, held, lin: a.lin.iter().cloned().chain(minus).collect(), ..V::new(format!("({op} {x} {y})"), ty) }
            }
            "*" => {
                k.close(&[&a, &b]);
                V { none, held, ..V::new(format!("(* {x} {y})"), ty) }
            }
            "/" => match nb.filter(|n| *n != 0.0) {
                Some(_) => {
                    let by = format!("(/ 1.0 {y})");
                    V { none, held, lin: self.scaled(k, V { v: x.clone(), ty, ..a }, &by)?.lin, ..V::new(format!("(/ {x} {y})"), ty) }
                }
                None => {
                    k.close(&[&a, &b]);
                    // a float is nothing when the engine holds nothing
                    let zero = if b.held.is_some() { same(&k.float(&b)?, "0.0") } else { same(&y, "0.0") };
                    V { none: or([none, if nb == Some(0.0) { "true".into() } else { zero }]), held, ..V::new(format!("(/ {x} {y})"), ty) }
                }
            },
            "%" => {
                k.close(&[&a, &b]);
                let zero = same(&y, empty(ty));
                let v = if ty == Ty::Int { format!("(ite (>= {x} 0) (mod {x} {y}) (- (mod (- {x}) {y})))") } else { format!("(- {x} (* {y} (to_real {})))", cut(&format!("(/ {x} {y})"))) };
                V { none: or([none, if nb == Some(0.0) { "true".into() } else if nb.is_some() { "false".into() } else { zero }]), ..V::new(v, ty) }
            }
            _ => return Err(format!("`{op}` has no formula")),
        })
    }

    fn path(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row, p: &[String]) -> Res<V> {
        let g = self.sides[side];
        if p.is_empty() {
            return Ok(V::new("true", Ty::Bool));
        }
        if p == ["now"] && find(g.p, e, "now").is_none() {
            return Ok(self.now(k, side));
        }
        // any grouping of the rows that all others lead to
        if p[0].is_empty() {
            return match p.get(2) {
                None => Ok(V::new(k.call(&format!("|any group of {}|", r.base), &r.args(), &r.sorts(), "Int"), Ty::Int).or_none(not(&r.there))),
                Some(l) => {
                    let l = e.link(l).ok_or("a way that is none")?;
                    let q = self.partner(k, side, e, r, l)?;
                    let rest: Vec<String> = p[..2].iter().chain(&p[3..]).cloned().collect();
                    self.path(k, side, g.entity(&l.to), &q, &rest)
                }
            };
        }
        if p.len() > 1 && p[0] == e.name && e.link(&p[0]).is_none() {
            return self.path(k, side, e, r, &p[1..]);
        }
        match way(g.p, e, p) {
            Some(Found::Attr(a)) => {
                let v = self.value(k, &At::Row(side, e, r.clone()), &a.expr)?;
                match &a.ty {
                    Some(t) if v.ty == Ty::Unknown => {
                        let ty = Ty::parse(t);
                        Ok(V { v: k.to(&v, ty)?, ty, ..v })
                    }
                    _ => Ok(v),
                }
            }
            Some(Found::Link(l)) => {
                let q = self.partner(k, side, e, r, l)?;
                Ok(self.path(k, side, g.entity(&l.to), &q, &p[1..])?.or_none(not(&q.there)))
            }
            Some(Found::Column(c)) => self.column(k, side, e, r, c),
            None => Err(format!("nobody knows `{}`", p.join("."))),
        }
    }

    /// The time of the run is the same for both programs, unless they look at two clocks.
    fn now(&self, k: &mut Ask<'a>, side: usize) -> V {
        let name = self.sides[side].p.clock.as_ref().map_or("|now|".to_string(), |(t, c)| format!("|now {t} {c}|"));
        k.declare(&name, "", "Int");
        V::new(name, Ty::Time)
    }

    fn column(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row, c: &Column) -> Res<V> {
        let ty = Ty::parse(&c.ty);
        // what may be missing, and which values there are, says the last program
        let n = self.sides.len() - 1;
        let last = self.sides[n].p;
        let said = match &e.from {
            From::Source { name, .. } if side < n => last.source(name).and_then(|s| s.columns.iter().find(|x| x.name == c.name)).cloned(),
            From::Sql { .. } if side < n => last.entities.iter().filter(|f| self.base(n, f) == r.base).find_map(|f| if let From::Sql { columns, .. } = &f.from { columns.iter().find(|x| x.name == c.name).cloned() } else { None }),
            _ => None,
        };
        let said = said.unwrap_or_else(|| c.clone());
        let (v, none) = match e.key.iter().position(|n| *n == c.name) {
            Some(i) => (r.keys[i].v.clone(), r.keys[i].none.clone()),
            None => {
                let v = k.call(&format!("|{}.{}:{}|", r.base, c.name, c.ty.replace(['|', '\\'], "!")), &r.args(), &r.sorts(), sort(ty));
                let none = if said.null { k.call(&format!("|no {}.{}|", r.base, c.name), &r.args(), &r.sorts(), "Bool") } else { "false".into() };
                (v, none)
            }
        };
        if ty == Ty::Text {
            k.fact(format!("(>= {v} 0.0)"));
            let there = |k: &mut Ask<'a>| if matches!(e.from, From::Pair { .. }) { r.there.clone() } else { k.call(&format!("|{} is there|", r.base), &r.args(), &r.sorts(), "Bool") };
            if let Some(all) = said.values.as_ref().filter(|_| !said.open) {
                let one: Vec<String> = all.iter().map(|t| k.text(t)).map(|t| same(&v, &t)).collect();
                let blank = if said.blank { same(&v, "0.0") } else { "false".into() };
                let there = there(k);
                k.fact(implies(&there, &or(one.into_iter().chain([none.clone(), blank]))));
            } else if !said.blank {
                // an empty text stops a run where nobody said that it can be there
                let there = there(k);
                k.fact(implies(&there, &or([none.clone(), not(&same(&v, "0.0"))])));
            }
        }
        let blank = if c.blank { same(&v, "0.0") } else { "false".into() };
        let none = or([none, blank]);
        if let Some(Means::Value(x)) = &c.means {
            let other = self.value(k, &At::Row(side, e, r.clone()), x)?;
            let other = if ty == Ty::Float { k.float(&other)? } else { k.to(&other, ty)? };
            return Ok(V::cell(format!("(ite {none} {other} {v})"), ty));
        }
        Ok(V { none, ..V::cell(v, ty) })
    }

    // ---- functions ----

    fn function(&mut self, k: &mut Ask<'a>, side: usize, c: &Call, a: Vec<V>) -> Res<V> {
        k.close(&a.iter().collect::<Vec<_>>());
        let a: Vec<V> = a.into_iter().map(|v| V { lin: vec![], ..v }).collect();
        let any_none = or(a.iter().map(|v| v.none.clone()));
        let one = a.first().cloned().unwrap_or(V::new("true", Ty::Bool));
        if c.native().is_some() {
            if c.moody() {
                return Err(format!("`{}` can say something else every time", c.name));
            }
            return Ok(k.unknown(&self.engine_name(side, c), &a, Ty::Unknown, true));
        }
        Ok(match c.name.as_str() {
            "day" | "week" | "month" | "quarter" | "year" | "hour" | "weekday" => self.calendar(k, side, &c.name, &one)?,
            "abs" if numeric(one.ty) => V { v: format!("(ite (>= {0} {1}) {0} (- {0}))", one.v, empty(one.ty)), held: one.held.as_ref().map(|h| format!("(ite (>= {h} 0.0) {h} (- {h}))")), ..one },
            // these jump with the last digit
            "floor" if one.held.is_some() => V { none: one.none.clone(), ..V::cell(format!("(to_real (to_int {}))", k.float(&one)?), one.ty) },
            "ceil" if one.held.is_some() => V { none: one.none.clone(), ..V::cell(format!("(- (to_real (to_int (- {}))))", k.float(&one)?), one.ty) },
            "round" if one.held.is_some() => {
                let digits = a.get(1).cloned().unwrap_or(V::new("0", Ty::Int));
                V { none: any_none, ..V::cell(k.step("round", &[&one, &digits])?.expect("a float"), one.ty) }
            }
            "floor" | "ceil" | "round" if one.ty == Ty::Int && a.len() == 1 => one,
            "floor" if numeric(one.ty) => V { v: format!("(to_real (to_int {}))", one.v), ..one },
            "ceil" if numeric(one.ty) => V { v: format!("(- (to_real (to_int (- {}))))", one.v), ..one },
            "round" if numeric(one.ty) => {
                let digits = match a.get(1) {
                    None => 0,
                    Some(n) => n.v.parse::<u32>().map_err(|_| "it is rounded to a number of digits that is not written")?,
                };
                if one.ty == Ty::Int {
                    return Ok(one);
                }
                let (x, ten) = (&one.v, format!("1{}.0", "0".repeat(digits as usize)));
                let up = |x: &str| format!("(/ (to_real (to_int (+ (* {x} {ten}) 0.5))) {ten})");
                V { v: format!("(ite (>= {x} 0.0) {} (- {}))", up(x), up(&format!("(- {x})"))), ..one }
            }
            "greatest" | "least" => {
                let mut out = one;
                for b in a.into_iter().skip(1) {
                    // which one is larger when one is missing? nobody knows
                    if out.ty == Ty::Null || b.ty == Ty::Null {
                        out = V { none: "true".into(), ..if out.ty == Ty::Null { b } else { out } };
                        continue;
                    }
                    let ty = common(out.ty, b.ty)?;
                    if matches!(ty, Ty::Unknown | Ty::Bool) {
                        return Err(format!("`{}` of something that only the engine can compare", c.name));
                    }
                    let (x, y) = (k.to(&out, ty)?, k.to(&b, ty)?);
                    let more = if c.name == "greatest" { ">=" } else { "<=" };
                    let (first, held) = if out.held.is_some() || b.held.is_some() {
                        let (p, q) = (k.float(&out)?, k.float(&b)?);
                        let first = format!("({more} {p} {q})");
                        let held = ite(&first, &p, &q);
                        (first, Some(held))
                    } else {
                        (format!("({more} {x} {y})"), None)
                    };
                    out = V { none: or([out.none.clone(), b.none.clone()]), held, ..V::new(ite(&first, &x, &y), ty) };
                }
                out
            }
            "int" => match one.ty {
                Ty::Int => one,
                Ty::Dec | Ty::Float => V { v: cut(one.held.as_ref().unwrap_or(&one.v)), ty: Ty::Int, held: None, ..one },
                _ => V { none: any_none, ..k.unknown("int", &[one], Ty::Int, false) },
            },
            "float" if numeric(one.ty) => V { v: k.to(&one, Ty::Float)?, ty: Ty::Float, held: Some(k.float(&one)?), ..one },
            "date" if one.ty == Ty::Date => one,
            "date" if one.ty == Ty::Time => V { v: format!("(div {} {A_DAY})", one.v), ty: Ty::Date, ..one },
            "text" if one.ty == Ty::Text => one,
            "float" | "date" => V { none: any_none, ..k.unknown(&c.name, &[one], Ty::parse(&c.name), false) },
            "text" | "lower" | "upper" | "trim" | "replace" | "substr" => V { none: any_none, ..k.unknown(&c.name, &a, Ty::Text, false) },
            "concat" => {
                let mut out = V { ty: Ty::Text, ..one };
                for b in a.into_iter().skip(1) {
                    out = self.binary(k, "||", out, b)?;
                }
                out
            }
            "length" => {
                let v = k.unknown("length", &a, Ty::Int, false);
                k.fact(format!("(>= {} 0)", v.v));
                V { none: any_none, ..v }
            }
            n => return Err(format!("`{n}` has no formula")),
        })
    }

    /// A function or a text of the engine: nobody knows what it does, but it does the same twice.
    fn engine_name(&self, side: usize, c: &Call) -> String {
        let text = if c.text.is_empty() { format!("{}{}", c.name, if c.distinct { " distinct" } else { "" }) } else { format!("{} {}", c.name, fingerprint(&c.text.join("\u{1}"))) };
        format!("{text}{}", self.sides[side].objects_meaning(&c.objects))
    }

    fn calendar(&mut self, k: &mut Ask<'a>, side: usize, word: &str, v: &V) -> Res<V> {
        let zone = self.sides[side].p.zone.clone().unwrap_or("UTC".into());
        let utc = matches!(zone.as_str(), "UTC" | "Etc/UTC");
        let whole = |x: String, ty: Ty| V { none: v.none.clone(), ..V::new(x, ty) };
        let day = match v.ty {
            Ty::Null => return Ok(v.clone()),
            Ty::Date if word == "hour" => return Err("a day has no hour".into()),
            Ty::Date => v.v.clone(),
            Ty::Time if word == "hour" && utc => return Ok(whole(format!("(mod (div {} 3600000000) 24)", v.v), Ty::Int)),
            Ty::Time if word == "hour" => {
                let h = k.call(&format!("|hour {zone}|"), std::slice::from_ref(&v.v), "Int", "Int");
                k.fact(format!("(<= 0 {h} 23)"));
                return Ok(whole(h, Ty::Int));
            }
            Ty::Time if utc => format!("(div {} {A_DAY})", v.v),
            Ty::Time => {
                let f = format!("|day {zone}|");
                let d = k.call(&f, std::slice::from_ref(&v.v), "Int", "Int");
                k.fact(format!("(<= (- (div {} {A_DAY}) 1) {d} (+ (div {} {A_DAY}) 1))", v.v, v.v));
                remember(k, &f, &v.v, &d);
                d
            }
            _ => return Err(format!("the {word} of a {}", v.ty.name())),
        };
        Ok(match word {
            "day" => whole(day, Ty::Date),
            // 1970-01-01 was a Thursday
            "week" => whole(format!("(- {day} (mod (+ {day} 3) 7))"), Ty::Date),
            "weekday" => whole(format!("(+ (mod (+ {day} 3) 7) 1)"), Ty::Int),
            _ => {
                if let Some(n) = numeral(&day) {
                    return Ok(whole(number(&begin(word, n as i64).to_string(), true), Ty::Date));
                }
                let mut first = |f: &str, a: &str, days: i64, also: &[&str]| {
                    let r = k.call(f, &[a.to_string()], "Int", "Int");
                    k.fact(format!("(<= (- {a} {days}) {r} {a})"));
                    for g in also {
                        k.declare(g, "Int", "Int");
                        k.fact(format!("(= ({g} {r}) {r})"));
                    }
                    remember(k, f, a, &r);
                    r
                };
                let month = first("month", &day, 30, &["month"]);
                whole(match word {
                    "month" => month,
                    "quarter" => first("quarter", &month, 61, &["month", "quarter"]),
                    _ => first("year", &month, 335, &["month", "quarter", "year"]),
                }, Ty::Date)
            }
        })
    }

    // ---- many rows ----

    fn row_call(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row, x: &X, c: &Call) -> Res<V> {
        let g = self.sides[side];
        if let Some((per, order)) = &c.per {
            return self.window(k, side, e, r, c, per, order);
        }
        if c.gathers() {
            // the many rows of another thing that belong to this one
            let child = first_name(x).and_then(|n| g.p.entity(&n)).ok_or("rows of nothing")?;
            let l = child.links.iter().find(|l| l.to == e.name).ok_or("rows without a way here")?;
            let c = Call { args: c.args.iter().map(|a| without(a, &child.name)).collect(), filter: c.filter.as_ref().map(|f| without(f, &child.name)), ..c.clone() };
            let at: Vec<V> = r.keys.clone();
            let per = g.keys(l, l.span);
            let v = self.gather(k, side, child, &e.name, &c, vec![], per.clone(), at.clone(), false)?;
            // a total is not known before all of its parts are
            let late: Vec<X> = c.args.iter().filter(|a| g.waits(a, child)).map(|a| X { span: x.span, e: E::IsNull(Box::new(a.clone()), false) }).collect();
            let Some(late) = late.into_iter().reduce(|a, b| X { span: x.span, e: E::Bin("or", Box::new(a), Box::new(b)) }) else { return Ok(v) };
            let n = self.sum(k, Use { side, home: child, whole: &e.name, arg: None, known: vec![], when: c.filter.iter().cloned().chain([late]).collect(), per, at, term: String::new(), ty: Ty::Int });
            k.close(&[&v]);
            return Ok(V { lin: vec![], ..v.or_none(format!("(> {} 0)", n.v)) });
        }
        if c.name == "split" {
            return self.value(k, &At::Row(side, e, r.clone()), &c.args[2]);
        }
        let here = At::Row(side, e, r.clone());
        if let ("hours" | "minutes" | "seconds", [X { e: E::Bin("-", a, b), .. }]) = (c.name.as_str(), &c.args[..]) {
            let (a, b) = (self.value(k, &here, a)?, self.value(k, &here, b)?);
            if a.ty != Ty::Time || b.ty != Ty::Time {
                return Err("time between two things that are no moments".into());
            }
            // the seconds that begin in between
            let n = format!("(- (div {} 1000000) (div {} 1000000))", a.v, b.v);
            let none = or([a.none, b.none]);
            return Ok(V { none, ..match c.name.as_str() {
                "seconds" => V::new(n, Ty::Int),
                w => self.binary(k, "/", V::new(n, Ty::Int), V::new(if w == "hours" { "3600" } else { "60" }, Ty::Int))?,
            } });
        }
        let a = c.args.iter().map(|a| self.value(k, &here, a)).collect::<Res<Vec<_>>>()?;
        self.function(k, side, c, a)
    }

    /// One value of the rows of `home` for which `per` is `at`. `bare`: a sum of nothing is missing, not 0.
    #[allow(clippy::too_many_arguments)]
    fn gather(&mut self, k: &mut Ask<'a>, side: usize, home: &'a Entity, whole: &'a str, c: &Call, when: Vec<X>, per: Vec<X>, at: Vec<V>, bare: bool) -> Res<V> {
        let g = self.sides[side];
        let when: Vec<X> = when.into_iter().chain(c.filter.clone()).collect();
        let arg = c.args.first().filter(|a| !matches!(&a.e, E::Path(p) if p.is_empty())).cloned();
        let ty = arg.as_ref().map_or(Ty::Int, |a| g.info(a, home).map_or(Ty::Unknown, |i| i.ty));
        let count = |s: &mut Self, k: &mut Ask<'a>, known: Vec<X>| s.sum(k, Use { side, home, whole, arg: None, known, when: when.clone(), per: per.clone(), at: at.clone(), term: String::new(), ty: Ty::Int });
        if !c.distinct && c.at_last.is_none() {
            match (c.name.as_str(), arg.clone()) {
                ("count", None) => return Ok(count(self, k, vec![])),
                ("count", Some(a)) => return Ok(count(self, k, vec![a])),
                ("sum" | "avg", Some(a)) if numeric(ty) => {
                    let s = self.sum(k, Use { side, home, whole, arg: Some(a.clone()), known: vec![a.clone()], when: when.clone(), per: per.clone(), at: at.clone(), term: String::new(), ty });
                    if c.name == "sum" && !bare {
                        return Ok(s);
                    }
                    let n = count(self, k, vec![a]);
                    let none = format!("(= {} 0)", n.v);
                    if c.name == "sum" {
                        return Ok(V { none, ..s });
                    }
                    k.close(&[&s, &n]);
                    let held = k.step("mean", &[&s, &n])?;
                    return Ok(V { none, held, ..V::new(format!("(/ {} (to_real {}))", k.to(&s, Ty::Float)?, n.v), Ty::Float) });
                }
                _ => (),
            }
        }
        // something else: the same rows with the same values give the same
        let full = matches!(c.name.as_str(), "count") || c.name == "sum" && !bare && c.at_last.is_none();
        let mut parts: Vec<X> = c.args.iter().filter(|a| !matches!(&a.e, E::Path(p) if p.is_empty())).cloned().collect();
        let single = parts.len() == 1 && c.native().is_none() && c.at_last.is_none() && !matches!(c.name.as_str(), "first" | "last");
        let known = if single { parts.clone() } else { vec![] };
        let name = format!("{}{} of {}", self.engine_name(side, c), if c.distinct { " distinct" } else { "" }, parts.len());
        parts.extend(c.at_last.iter().flat_map(|(t, p)| std::iter::once(t.clone()).chain(p.iter().cloned())));
        let groups = per.len();
        parts.extend(per);
        let id = self.class(Many { side, home, whole, name: format!("{name} last {} per {groups}", c.at_last.is_some()), known, when, parts })?;
        let ty = match c.name.as_str() {
            "count" => Ty::Int,
            "avg" => Ty::Float,
            _ if c.native().is_some() => Ty::Unknown,
            _ => ty,
        };
        Ok(k.unknown(&format!("many {id}"), &at, ty, !full))
    }

    fn sum(&mut self, k: &mut Ask<'a>, u: Use<'a>) -> V {
        let g = self.sides[u.side];
        let say = |v: &[X]| v.iter().map(|x| g.meaning(x, u.home)).collect::<Vec<_>>().join(",");
        let counted = g.counted_in(u.home, u.whole).map(|c| g.meaning(&c, u.home)).unwrap_or_default();
        let mut when: Vec<String> = u.when.iter().map(|x| g.meaning(x, u.home)).collect();
        when.sort();
        let text = format!("{} {} {counted} of {} known {} when {} per {}", self.base(u.side, u.home), g.rows_meaning(u.home), say(u.arg.as_slice()), say(&u.known), when.join(" and "), say(&u.per));
        let at: Vec<V> = u.at.iter().map(|v| V { lin: vec![], ..v.clone() }).collect();
        let mut v = k.unknown(&format!("sum {}", fingerprint(&text)), &at, u.ty, false);
        if u.ty == Ty::Float {
            // the last digits hang on the steps, and those on how it is written
            v.held = Some(k.unknown(&format!("steps {}", fingerprint(&text)), &at, u.ty, false).v);
        }
        if u.arg.is_none() {
            k.fact(format!("(>= {} 0)", v.v));
        }
        let i = k.uses.iter().position(|o| o.term == v.v && o.side == u.side).unwrap_or_else(|| {
            k.uses.push(Use { term: v.v.clone(), ..u });
            k.uses.len() - 1
        });
        V { lin: vec![("1.0".into(), i)], ..v }
    }

    /// Values over the rows that share something with this one.
    #[allow(clippy::too_many_arguments)]
    fn window(&mut self, k: &mut Ask<'a>, side: usize, e: &'a Entity, r: &Row, c: &Call, per: &[X], order: &[(X, bool)]) -> Res<V> {
        let g = self.sides[side];
        let here = At::Row(side, e, r.clone());
        let at = per.iter().map(|x| self.value(k, &here, x)).collect::<Res<Vec<_>>>()?;
        k.close(&at.iter().collect::<Vec<_>>());
        let is_null = |x: &X| X { span: x.span, e: E::IsNull(Box::new(x.clone()), false) };
        let inside = Call { per: None, ..c.clone() };
        let v = if order.is_empty() && !matches!(c.name.as_str(), "next" | "previous" | "row" | "rank") {
            self.gather(k, side, e, "", &inside, vec![], per.to_vec(), at.clone(), true)?
        } else {
            // the place of the row matters, so the value hangs on the row as well
            let args: Vec<X> = c.args.iter().filter(|a| !matches!(&a.e, E::Path(p) if p.is_empty())).cloned().collect();
            let ways: String = order.iter().map(|o| if o.1 { "v" } else { "^" }).collect();
            // what stands in `where` leaves a hole, not a gap in the row of siblings
            let hole: Vec<X> = c.filter.iter().cloned().collect();
            let name = format!("{} of {} by {ways} hole {}", self.engine_name(side, c), args.len(), hole.len());
            let ty = match c.name.as_str() {
                "count" | "rank" | "row" => Ty::Int,
                "avg" => Ty::Float,
                _ if c.native().is_some() => Ty::Unknown,
                _ => args.first().map_or(Ty::Int, |a| g.info(a, e).map_or(Ty::Unknown, |i| i.ty)),
            };
            let parts = args.into_iter().chain(hole).chain(per.iter().cloned()).chain(order.iter().map(|o| o.0.clone())).collect();
            let id = self.class(Many { side, home: e, whole: "", name, known: vec![], when: vec![], parts })?;
            let own: Vec<V> = at.iter().cloned().map(|v| V { lin: vec![], ..v }).chain(r.keys.iter().cloned()).collect();
            k.unknown(&format!("many {id}"), &own, ty, !matches!(c.name.as_str(), "count" | "rank" | "row"))
        };
        // what waits among the siblings makes their total, and their order, wait as well
        let carries = matches!(c.name.as_str(), "next" | "previous" | "first" | "last");
        let late: Vec<X> = c.args.iter().filter(|_| !carries).chain(order.iter().map(|o| &o.0)).filter(|x| g.waits(x, e)).map(is_null).collect();
        // a row that does not count has no siblings
        let alone = not(&self.counts(k, side, e, r)?);
        let Some(late) = late.into_iter().reduce(|a, b| X { span: a.span, e: E::Bin("or", Box::new(a), Box::new(b)) }) else { return Ok(v.or_none(alone)) };
        let n = self.sum(k, Use { side, home: e, whole: "", arg: None, known: vec![], when: c.filter.iter().cloned().chain([late]).collect(), per: per.to_vec(), at, term: String::new(), ty: Ty::Int });
        k.close(&[&v]);
        Ok(V { lin: vec![], ..v.or_none(alone).or_none(format!("(> {} 0)", n.v)) })
    }

    /// The number of "the same rows with the same values". Two of them that are written in another way can be one.
    fn class(&mut self, m: Many<'a>) -> Res<usize> {
        let g = self.sides[m.side];
        let say = |v: &[X]| v.iter().map(|x| g.meaning(x, m.home)).collect::<Vec<_>>().join(",");
        let counted = g.counted_in(m.home, m.whole).map(|c| g.meaning(&c, m.home)).unwrap_or_default();
        let base = self.base(m.side, m.home);
        let text = format!("{base} {} {counted} {} {} when {} known {}", g.rows_meaning(m.home), m.name, say(&m.parts), say(&m.when), say(&m.known));
        if let Some(i) = self.known.get(&text) {
            return Ok(*i);
        }
        let id = self.many.len();
        self.known.insert(text.clone(), id);
        self.many.push(m);
        for j in 0..id {
            let (a, b) = (&self.many[j], &self.many[id]);
            let shape = a.name == b.name && a.parts.len() == b.parts.len() && self.base(a.side, a.home) == base;
            if shape && self.alike(j, id).unwrap_or(false) {
                self.known.insert(text, j);
                return Ok(j);
            }
        }
        Ok(id)
    }

    /// Does every single row take part in both, with the same values?
    fn alike(&mut self, i: usize, j: usize) -> Res<bool> {
        let mut k = Ask::default();
        let keys = self.any(&mut k, self.many[j].side, self.many[j].home);
        let mut both = vec![];
        for n in [i, j] {
            let (side, e) = (self.many[n].side, self.many[n].home);
            let r = self.row(&mut k, side, e, keys.clone(), 0)?;
            let here = At::Row(side, e, r.clone());
            let whole = self.many[n].whole;
            let mut inside = vec![r.there.clone(), self.counts_in(&mut k, side, e, whole, &r)?];
            for x in self.many[n].when.clone() {
                inside.push(self.truth(&mut k, &here, &x)?.holds());
            }
            for x in self.many[n].known.clone() {
                inside.push(not(&self.value(&mut k, &here, &x)?.none));
            }
            let mut values = vec![];
            for x in self.many[n].parts.clone() {
                values.push(self.value(&mut k, &here, &x)?);
            }
            k.close(&values.iter().collect::<Vec<_>>());
            both.push((and(inside), values));
        }
        let (a, b) = (&both[0], &both[1]);
        let equal = a.1.iter().zip(&b.1).map(|(x, y)| self.identical(&mut k, x, y)).collect::<Res<Vec<_>>>()?;
        let goal = and([same(&a.0, &b.0), implies(&b.0, &and(equal))]);
        self.follows(&mut k, &goal)
    }

    /// The same value to look at, or both missing.
    fn equal(&self, k: &mut Ask<'a>, a: &V, b: &V) -> Res<String> {
        let ty = common(a.ty, b.ty)?;
        let (x, y) = (k.to(a, ty)?, k.to(b, ty)?);
        Ok(and([same(&a.none, &b.none), or([a.none.clone(), same(&x, &y)])]))
    }

    /// The same value for the engine too, to the last digit: one group, one place in an order.
    fn identical(&self, k: &mut Ask<'a>, a: &V, b: &V) -> Res<String> {
        if a.held.is_none() && b.held.is_none() {
            return self.equal(k, a, b);
        }
        let (x, y) = (k.float(a)?, k.float(b)?);
        Ok(and([same(&a.none, &b.none), or([a.none.clone(), same(&x, &y)])]))
    }

    // ---- sums, row by row ----

    /// Does this sum hold values that are sums of further rows?
    fn has_kids(&self, side: usize, e: &'a Entity, x: &X) -> bool {
        match &x.e {
            E::Path(p) if p.len() > 1 && p[0] == e.name && e.link(&p[0]).is_none() => self.has_kids(side, e, &X { e: E::Path(p[1..].to_vec()), span: x.span }),
            E::Path(p) => p.len() == 1 && matches!(find(self.sides[side].p, e, &p[0]), Some(Found::Attr(a)) if self.has_kids(side, e, &a.expr)),
            E::Call(c) if c.per.is_some() => false,
            E::Call(c) if c.gathers() => true,
            _ => x.parts().into_iter().any(|p| self.has_kids(side, e, p)),
        }
    }

    /// `x` as a sum of products, each with at most one sum of further rows in it. The sign, the factors, that sum.
    fn products(&self, side: usize, e: &'a Entity, x: &X) -> Vec<(bool, Vec<X>, Option<Call>)> {
        let whole = || vec![(false, vec![x.clone()], None)];
        if !self.has_kids(side, e, x) {
            return whole();
        }
        let g = self.sides[side];
        let minus = |v: Vec<(bool, Vec<X>, Option<Call>)>| v.into_iter().map(|(m, f, c)| (!m, f, c)).collect::<Vec<_>>();
        let times = |v: Vec<(bool, Vec<X>, Option<Call>)>, by: X| v.into_iter().map(|(m, mut f, c)| { f.push(by.clone()); (m, f, c) }).collect::<Vec<_>>();
        let one = X { e: E::Num("1".into()), span: x.span };
        match &x.e {
            E::Path(p) if p.len() > 1 => self.products(side, e, &X { e: E::Path(p[1..].to_vec()), span: x.span }),
            E::Path(p) => match way(g.p, e, p) {
                Some(Found::Attr(a)) => self.products(side, e, &a.expr),
                _ => whole(),
            },
            E::Neg(a) => minus(self.products(side, e, a)),
            E::Bin("+", a, b) => self.products(side, e, a).into_iter().chain(self.products(side, e, b)).collect(),
            E::Bin("-", a, b) => self.products(side, e, a).into_iter().chain(minus(self.products(side, e, b))).collect(),
            E::Bin("*", a, b) if !self.has_kids(side, e, b) => times(self.products(side, e, a), (**b).clone()),
            E::Bin("*", a, b) if !self.has_kids(side, e, a) => times(self.products(side, e, b), (**a).clone()),
            E::Bin("/", a, b) if !self.has_kids(side, e, b) => times(self.products(side, e, a), X { e: E::Bin("/", Box::new(one), b.clone()), span: x.span }),
            // a sum of rows is never missing, only one that waits is
            E::Else(a, _) if self.surely(side, e, a) => self.products(side, e, a),
            E::Case(whens, other) if whens.iter().all(|w| !self.has_kids(side, e, &w.0)) => {
                let mut out = vec![];
                for (i, v) in whens.iter().map(|w| &w.1).chain(other.as_deref()).enumerate() {
                    let zero = X { e: E::Num("0".into()), span: x.span };
                    let only = E::Case(whens.iter().enumerate().map(|(j, w)| (w.0.clone(), if i == j { one.clone() } else { zero.clone() })).collect(), Some(Box::new(if i == whens.len() { one.clone() } else { zero })));
                    out.extend(times(self.products(side, e, v), X { e: only, span: x.span }));
                }
                out
            }
            E::Call(c) if c.name == "split" => self.products(side, e, &c.args[2]),
            E::Call(c) if matches!(c.name.as_str(), "sum" | "count") && !c.distinct && c.at_last.is_none() => {
                let Some(child) = first_name(x).and_then(|n| g.p.entity(&n)) else { return whole() };
                let c = Call { args: c.args.iter().map(|a| without(a, &child.name)).collect(), filter: c.filter.as_ref().map(|f| without(f, &child.name)), ..(**c).clone() };
                if c.args.iter().any(|a| g.waits(a, child)) { whole() } else { vec![(false, vec![], Some(Call { name: format!("{} {}", c.name, child.name), ..c }))] }
            }
            _ => whole(),
        }
    }

    /// Never missing, by its shape.
    fn surely(&self, side: usize, e: &'a Entity, x: &X) -> bool {
        let g = self.sides[side];
        match &x.e {
            E::Path(p) if p.len() == 1 => match way(g.p, e, p) {
                Some(Found::Attr(a)) => self.surely(side, e, &a.expr),
                Some(Found::Column(c)) => !c.optional && !c.blank || matches!(c.means, Some(Means::Value(_))),
                _ => false,
            },
            E::Num(_) => true,
            E::Neg(a) => self.surely(side, e, a),
            E::Bin("+" | "-" | "*", a, b) => self.surely(side, e, a) && self.surely(side, e, b),
            E::Call(c) if c.per.is_none() && matches!(c.name.as_str(), "sum" | "count") => first_name(x).and_then(|n| g.p.entity(&n)).is_some_and(|child| !c.args.iter().any(|a| g.waits(&without(a, &child.name), child))),
            _ => false,
        }
    }

    /// The rows far down that a sum is made of: from the one that brings the amount up to the one that is counted.
    fn ways(&self, side: usize, e: &'a Entity, whole: &'a str, up: Option<&'a Link>, arg: Option<&X>, known: &[X], when: &[X]) -> Vec<(bool, Vec<Step<'a>>)> {
        let step = |factors: Vec<X>| Step { e, whole, up, when: when.to_vec(), known: known.to_vec(), factors };
        let Some(arg) = arg else { return vec![(false, vec![step(vec![])])] };
        let g = self.sides[side];
        let mut out = vec![];
        for (minus, factors, kid) in self.products(side, e, arg) {
            let Some(c) = kid else {
                out.push((minus, vec![step(factors)]));
                continue;
            };
            let child = g.p.entity(c.name.split_once(' ').expect("named with its rows").1).expect("just found");
            let l = child.links.iter().find(|l| l.to == e.name).expect("checked");
            let inner = c.args.first().filter(|a| !matches!(&a.e, E::Path(p) if p.is_empty()));
            let sum = c.name.starts_with("sum");
            for (m, steps) in self.ways(side, child, &e.name, Some(l), inner.filter(|_| sum), &inner.into_iter().cloned().collect::<Vec<_>>(), &c.filter.iter().cloned().collect::<Vec<_>>()) {
                out.push((minus != m, std::iter::once(step(factors.clone())).chain(steps).collect()));
            }
        }
        out
    }

    /// Two times "sums that stand together": is the first one equal to the second (or never above it), for every database?
    fn compare(&mut self, a: &[(String, Use<'a>)], b: &[(String, Use<'a>)], word: &str) -> Res<bool> {
        let first = a.first().or(b.first()).ok_or("no sums")?;
        let at: Vec<(String, String, Ty)> = first.1.at.iter().map(|v| (v.v.clone(), v.none.clone(), v.ty)).collect();
        if a.iter().chain(b).any(|(_, u)| u.at.len() != at.len() || u.at.iter().zip(&at).any(|(v, w)| (&v.v, &v.none, v.ty) != (&w.0, &w.1, w.2))) {
            return Ok(false); // totals of other groups
        }
        // what each kind of row adds
        let mut by_rows: BTreeMap<String, Vec<(String, usize, Vec<Step<'a>>, Vec<X>)>> = BTreeMap::new();
        for (sign, all) in [("1.0", a), ("(- 1.0)", b)] {
            for (coef, u) in all {
                for (minus, steps) in self.ways(u.side, u.home, u.whole, None, u.arg.as_ref(), &u.known, &u.when) {
                    let base = self.base(u.side, steps.last().expect("at least one").e);
                    by_rows.entry(base).or_default().push((format!("(* {sign} {}{coef})", if minus { "(- 1.0) " } else { "" }), u.side, steps, u.per.clone()));
                }
            }
        }
        for all in by_rows.into_values() {
            let mut k = Ask::default();
            let bottom = all[0].2.last().expect("at least one").e;
            let keys = self.any(&mut k, all[0].1, bottom);
            // one group, whichever
            let group: Vec<V> = at.iter().enumerate().map(|(i, (_, none, ty))| {
                k.declare(&format!("|group {i}|"), "", sort(*ty));
                if none != "false" {
                    k.declare(&format!("|no group {i}|"), "", "Bool");
                }
                V { none: if none == "false" { "false".into() } else { format!("|no group {i}|") }, ..V::cell(format!("|group {i}|"), *ty) }
            }).collect();
            let mut sum = vec![];
            for (coef, side, steps, per) in all {
                let mut r = self.row(&mut k, side, bottom_of(&steps), keys.clone(), 0)?;
                let (mut inside, mut amount) = (vec![], vec![coef]);
                for (i, s) in steps.iter().enumerate().rev() {
                    let here = At::Row(side, s.e, r.clone());
                    inside.push(r.there.clone());
                    inside.push(self.counts_in(&mut k, side, s.e, s.whole, &r)?);
                    for x in &s.when {
                        inside.push(self.truth(&mut k, &here, x)?.holds());
                    }
                    for x in &s.known {
                        let v = self.value(&mut k, &here, x)?;
                        inside.push(not(&v.none));
                    }
                    for x in &s.factors {
                        let v = self.value(&mut k, &here, x)?;
                        k.close(&[&v]);
                        inside.push(not(&v.none));
                        amount.push(k.to(&v, Ty::Float)?);
                    }
                    if i > 0 {
                        r = self.partner(&mut k, side, s.e, &r, s.up.ok_or("no way up")?)?;
                        r.depth = 0;
                        continue;
                    }
                    for (x, d) in per.iter().zip(&group) {
                        let v = self.value(&mut k, &here, x)?;
                        k.close(&[&v]);
                        inside.push(self.identical(&mut k, &v, d)?);
                    }
                }
                sum.push(ite(&and(inside), &if amount.len() == 1 { amount.remove(0) } else { format!("(* {})", amount.join(" ")) }, "0.0"));
            }
            let total = if sum.len() == 1 { sum.remove(0) } else { format!("(+ {})", sum.join(" ")) };
            if !self.follows(&mut k, &format!("({word} {total} 0.0)"))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // ---- questions ----

    /// The names after `by`, with one group of theirs that stands for all.
    fn group(&mut self, k: &mut Ask<'a>, side: usize, question: &'a Question) -> Res<Group<'a>> {
        let g = self.sides[side];
        let root = g.types.borrow().root(question).map_err(|f| f.title)?;
        let mut by = vec![];
        for (i, d) in question.by.iter().enumerate() {
            let name = d.name.clone().unwrap_or_else(|| said(&d.expr, i));
            let home = root.or_else(|| g.types.borrow().all_homes(question).first().and_then(|h| g.p.entity(h))).ok_or("rows of nothing")?;
            let x = g.types.borrow().place(&d.expr, home, root).map_err(|f| f.title)?;
            let ty = g.info(&x, home).map_err(|f| f.title)?.ty;
            // both programs speak of the same group
            let (v, none) = (format!("|by {name} {}|", ty.name()), format!("|no {name}|"));
            k.declare(&v, "", sort(ty));
            k.declare(&none, "", "Bool");
            by.push((name, d.expr.clone(), V { none, ..V::cell(v, ty) }));
        }
        Ok(Group { only: question.only.clone(), root, home: None, by, time: crate::check::Checker::time_dim(question) })
    }

    fn name(&mut self, k: &mut Ask<'a>, side: usize, g: &Group<'a>, p: &[String]) -> Res<V> {
        if p[0].is_empty() {
            return g.by.iter().find(|b| b.0 == p[1]).map(|b| b.2.clone()).ok_or(format!("no group is called `{}`", p[1]));
        }
        let program = self.sides[side].p;
        let m = program.measure(&p[0]).filter(|_| p.len() == 1).ok_or(format!("there is no number `{}`", p.join(".")))?;
        self.value(k, &At::Group(side, Group { home: program.entity(&m.entity).or(g.home), ..g.clone() }), &m.expr)
    }

    /// One aggregate of a question.
    fn leaf(&mut self, k: &mut Ask<'a>, side: usize, g: &Group<'a>, home: &'a Entity, c: &Call) -> Res<V> {
        let (when, per) = self.asked(side, g, home)?;
        self.gather(k, side, home, "", c, when, per, g.by.iter().map(|b| b.2.clone()).collect(), false)
    }

    /// Its conditions and its names, seen from the rows of `home`.
    fn asked(&self, side: usize, g: &Group<'a>, home: &'a Entity) -> Res<(Vec<X>, Vec<X>)> {
        let types = self.sides[side].types.borrow();
        let place = |x: &X| if matches!(&x.e, E::Path(p) if p.first().is_some_and(String::is_empty)) { self.any_group(side, x, home, g.root) } else { types.place(x, home, g.root).map_err(|f| f.title) };
        Ok((g.only.iter().map(place).collect::<Res<_>>()?, g.by.iter().map(|b| place(&b.1)).collect::<Res<_>>()?))
    }

    /// The way to the row whose group is asked for.
    fn any_group(&self, side: usize, x: &X, home: &'a Entity, root: Option<&'a Entity>) -> Res<X> {
        let root = root.ok_or("these numbers have no rows in common")?;
        let way = if home.name == root.name { vec![] } else { crate::check::route(self.sides[side].p, &home.name, &root.name).map_err(|_| "these numbers have no rows in common")? };
        Ok(X { e: E::Path([String::new(), "any".into()].into_iter().chain(way).collect()), span: x.span })
    }

    fn group_call(&mut self, k: &mut Ask<'a>, side: usize, g: &Group<'a>, x: &X, c: &Call) -> Res<V> {
        let gen_ = self.sides[side];
        let here = At::Group(side, g.clone());
        let null = |a: &X| X { span: a.span, e: E::IsNull(Box::new(a.clone()), false) };
        match c.name.as_str() {
            "waiting" | "complete" => {
                let mut leaves = vec![];
                let home = g.home;
                self.leaves(side, &c.args[0], home, &mut leaves);
                let late: Vec<(&'a Entity, Call)> = leaves.into_iter().filter(|(h, l)| l.args.first().is_some_and(|a| gen_.waits(a, h))).collect();
                let mut by_home: Vec<(&'a Entity, Vec<X>)> = vec![];
                for (h, l) in late {
                    let one = l.filter.iter().fold(null(&l.args[0]), |a, f| X { span: x.span, e: E::Bin("and", Box::new(a), Box::new(f.clone())) });
                    match by_home.iter_mut().find(|b| b.0.name == h.name) {
                        Some(b) if b.1.iter().any(|y| canon(y) == canon(&one)) => (),
                        Some(b) => b.1.push(one),
                        None => by_home.push((h, vec![one])),
                    }
                }
                let mut counts = vec![];
                for (h, all) in by_home {
                    let any = all.into_iter().reduce(|a, b| X { span: x.span, e: E::Bin("or", Box::new(a), Box::new(b)) });
                    counts.push(self.leaf(k, side, g, h, &Call { name: "count".into(), filter: any, ..Call::default() })?);
                }
                if c.name == "waiting" {
                    let mut all = counts.into_iter();
                    let first = all.next().ok_or("nothing waits")?;
                    return all.try_fold(first, |a, b| self.binary(k, "+", a, b));
                }
                let v = self.value(k, &here, &c.args[0])?;
                counts.iter().for_each(|n| k.close(&[n]));
                let zero = and(counts.iter().map(|n| format!("(= {} 0)", n.v)));
                Ok(v.or_none(not(&zero)))
            }
            "total" if c.per.is_some() => {
                // the same number for a coarser group, computed from its rows
                let mut by = vec![];
                for n in c.per.iter().flat_map(|p| &p.0).filter_map(|p| if let E::Path(n) = &p.e { Some(n.join(".")) } else { None }).filter(|n| n != "all") {
                    match g.by.iter().find(|b| b.0 == n) {
                        Some(b) => by.push(b.clone()),
                        None => {
                            let (i, _) = g.time.as_ref().ok_or("a longer time of groups without a time")?;
                            let v = self.calendar(k, side, &n, &g.by[*i].2.clone())?;
                            by.push((n.clone(), X::path(&[&n], x.span), v));
                        }
                    }
                }
                let v = self.value(k, &At::Group(side, Group { by, time: None, ..g.clone() }), &c.args[0])?;
                Ok(v)
            }
            "rank" | "running" | "previous" | "trailing" if c.of_groups() => {
                let id = self.number(side, g, &c.args[0])?;
                let v = {
                    k.quiet += 1;
                    let v = self.value(k, &here, &c.args[0]);
                    k.quiet -= 1;
                    v?
                };
                let more: Vec<String> = c.args[1..].iter().map(canon).chain(c.per.iter().flat_map(|p| &p.0).map(canon)).collect();
                let dims: Vec<V> = g.by.iter().map(|b| b.2.clone()).collect();
                let adds = gen_.types.borrow_mut().number(crate::check::kept(c.args[0].clone()), g.home).is_ok_and(|i| matches!(i.sum, crate::check::Sum::Flow(_)));
                let (ty, may) = match c.name.as_str() {
                    "rank" => (Ty::Int, false),
                    "previous" => (v.ty, !adds),
                    _ => (v.ty, v.none != "false"),
                };
                Ok(k.unknown(&format!("{} {} of number {id}", c.name, more.join(",")), &dims, ty, may))
            }
            _ if c.gathers() => {
                let home = g.home.ok_or("a number that counts rows of nothing")?;
                self.leaf(k, side, g, home, c)
            }
            _ => {
                let a = c.args.iter().map(|a| self.value(k, &here, a)).collect::<Res<Vec<_>>>()?;
                self.function(k, side, c, a)
            }
        }
    }

    fn leaves(&self, side: usize, x: &X, home: Option<&'a Entity>, out: &mut Vec<(&'a Entity, Call)>) {
        let p = self.sides[side].p;
        match &x.e {
            E::Path(n) if n.len() == 1 => {
                if let Some(m) = p.measure(&n[0]) {
                    self.leaves(side, &m.expr, p.entity(&m.entity).or(home), out);
                }
            }
            E::Call(c) if c.per.is_none() && c.gathers() => out.extend(home.map(|h| (h, (**c).clone()))),
            _ => x.parts().into_iter().for_each(|y| self.leaves(side, y, home, out)),
        }
    }

    /// A number asked of every group: the same one as before, or a new one.
    fn number(&mut self, side: usize, g: &Group<'a>, x: &X) -> Res<usize> {
        let gen_ = self.sides[side];
        let mut homes = vec![];
        gen_.types.borrow().homes(x, g.home.map(|h| h.name.as_str()), &mut homes);
        let mut text = format!("number {}", gen_.number_meaning(x, g.home));
        for h in homes.iter().filter_map(|h| gen_.p.entity(h)) {
            let (when, per) = self.asked(side, g, h)?;
            text += &when.iter().chain(&per).map(|y| gen_.meaning(y, h)).collect::<Vec<_>>().join(" by ");
        }
        if let Some(i) = self.known.get(&text) {
            return Ok(*i);
        }
        let id = self.numbers.len();
        self.known.insert(text.clone(), id);
        self.numbers.push((side, g.clone(), x.clone()));
        for j in 0..id {
            let (s, h, y) = self.numbers[j].clone();
            if h.by.len() != g.by.len() || h.by.iter().zip(&g.by).any(|(a, b)| a.0 != b.0 || a.2.ty != b.2.ty) {
                continue;
            }
            let mut k = Ask::default();
            for (_, _, v) in &g.by {
                k.declare(&v.v, "", sort(v.ty));
                k.declare(&v.none, "", "Bool");
            }
            let (Ok(a), Ok(b)) = (self.value(&mut k, &At::Group(s, h), &y), self.value(&mut k, &At::Group(side, g.clone()), x)) else { continue };
            k.close(&[&a, &b]);
            let goal = self.identical(&mut k, &a, &b)?;
            if self.follows(&mut k, &goal)? {
                self.known.insert(text, j);
                return Ok(j);
            }
        }
        Ok(id)
    }

    // ---- claims ----

    /// Is it true for every database that keeps the promises? What follows from single rows about sums is looked for only when it is needed.
    fn follows(&mut self, k: &mut Ask<'a>, goal: &str) -> Res<bool> {
        if goal == "true" {
            return Ok(true);
        }
        if self.depth > 5 {
            return Err("one sum inside of another one, too many times".into());
        }
        if self.solver.possible(&k.script(Some(goal))) == Some(false) {
            return self.sound(k);
        }
        let parts: Vec<Vec<(String, usize)>> = std::mem::take(&mut k.parts);
        let mut new = false;
        self.depth += 1;
        for (i, a) in parts.iter().enumerate() {
            for b in &parts[..i] {
                let of = |v: &Vec<(String, usize)>| -> Vec<(String, Use<'a>)> { v.iter().map(|(c, n)| (c.clone(), k.uses[*n].clone())).collect() };
                let (x, y) = (of(a), of(b));
                if together(&x) == together(&y) {
                    continue;
                }
                let sides: BTreeSet<usize> = x.iter().chain(&y).map(|u| u.1.side).collect();
                if sides.len() < self.sides.len() {
                    continue; // both in one program: that has nothing to do with a comparison of two
                }
                if self.compare(&x, &y, "=").unwrap_or(false) {
                    k.facts.push(format!("(= {} {})", together(&x), together(&y)));
                    new = true;
                }
            }
        }
        if let Some(word) = self.beside {
            let all: Vec<Vec<(String, Use<'a>)>> = parts.iter().map(|v| v.iter().map(|(c, n)| (c.clone(), k.uses[*n].clone())).collect()).collect();
            let said = |v: &[(String, Use<'a>)]| if v.is_empty() { "0.0".to_string() } else { together(v) };
            // each of them with each other one, and with nothing at all
            let nothing: Vec<(String, Use<'a>)> = vec![];
            for (i, a) in all.iter().chain([&nothing]).enumerate() {
                for (j, b) in all.iter().chain([&nothing]).enumerate() {
                    if i != j && (word != "=" || b.is_empty()) && self.compare(a, b, word).unwrap_or(false) {
                        k.facts.push(format!("({word} {} {})", said(a), said(b)));
                        new = true;
                    }
                }
            }
        }
        self.depth -= 1;
        if new && self.solver.possible(&k.script(Some(goal))) == Some(false) {
            return self.sound(k);
        }
        Ok(false)
    }

    /// Does a rule about numbers hold for every database that keeps the promises? Then no load can break it, and it is no witness either.
    pub fn claim(&mut self, c: &'a Claim) -> Proof {
        self.beside = Some(if c.op == "=" { "=" } else { "<=" });
        let proof = self.claimed(c);
        self.beside = None;
        match proof {
            Ok(true) => Proof::Proven,
            Ok(false) => Proof::Open("it does not follow from the promises".into()),
            Err(why) => Proof::Open(why),
        }
    }

    fn claimed(&mut self, c: &'a Claim) -> Res<bool> {
        let mut k = Ask::default();
        let g = self.group(&mut k, 0, &c.question)?;
        let here = At::Group(0, g);
        let a = self.value(&mut k, &here, &c.question.items[0].expr)?;
        let b = self.value(&mut k, &here, &c.question.items[1].expr)?;
        // what is not known yet breaks no rule, and between floats there is room for the last digits
        self.exactly += 1;
        let v = self.binary(&mut k, c.op, a, b);
        self.exactly -= 1;
        let v = v?;
        self.follows(&mut k, &or([v.none, v.v]))
    }

    /// From promises that contradict each other everything follows, so nothing is worth anything.
    fn sound(&mut self, k: &Ask<'a>) -> Res<bool> {
        match self.solver.possible(&k.script(None)) {
            Some(true) => Ok(true),
            Some(false) => Err("no database can keep all promises at once".into()),
            None => Err("nobody can say whether a database could keep all promises at once".into()),
        }
    }

    /// Does the last program stop on every row on which this guard of the first one stopped?
    pub fn held(&mut self, g: &crate::world::Guard<'a>) -> Proof {
        let mut k = Ask::default();
        let keys = self.any(&mut k, 0, g.e);
        let goal = self.row(&mut k, 0, g.e, keys, 0).and_then(|r| {
            let fine = self.truth(&mut k, &At::Row(0, g.e, r.clone()), g.x)?.holds();
            self.follows(&mut k, &implies(&r.there, &fine))
        });
        match goal {
            Ok(true) => Proof::Proven,
            Ok(false) => Proof::Open("a solver finds a database that gets through; only the engine can say whether it is real".into()),
            Err(why) => Proof::Open(why),
        }
    }

    /// Do these two outputs say the same, the first one of the old program?
    pub fn same(&mut self, a: &'a Output, b: &'a Output) -> Proof {
        match self.output(&a.question, &b.question) {
            Ok(None) => Proof::Proven,
            Ok(Some(why)) | Err(why) => Proof::Open(why),
        }
    }

    fn output(&mut self, a: &'a Question, b: &'a Question) -> Res<Option<String>> {
        let questions = [a, b];
        if a.each.is_some() != b.each.is_some() {
            return Ok(Some("one of them lists rows and the other one sums them up".into()));
        }
        let mut k = Ask::default();
        if a.each.is_some() {
            let e: Vec<&'a Entity> = questions.iter().enumerate().map(|(s, q)| self.sides[s].entity(q.each.as_ref().expect("both"))).collect();
            if self.base(0, e[0]) != self.base(1, e[1]) {
                return Ok(Some(format!("rows of `{}` are other rows than before", e[1].name)));
            }
            let keys = self.any(&mut k, 1, e[1]);
            let mut both = vec![];
            for (s, q) in questions.iter().enumerate() {
                let r = self.row(&mut k, s, e[s], keys.clone(), 0)?;
                let here = At::Row(s, e[s], r.clone());
                let mut inside = vec![r.there.clone(), self.counts(&mut k, s, e[s], &r)?];
                if let Some(o) = &q.only {
                    inside.push(self.truth(&mut k, &here, o)?.holds());
                }
                let items = self.sides[s].types.borrow().listed_items(q, e[s]);
                let values = items.iter().map(|i| Ok((i.name.clone().unwrap_or_default(), self.value(&mut k, &here, &i.expr)?))).collect::<Res<Vec<_>>>()?;
                both.push((and(inside), values));
            }
            return self.rows_equal(k, both);
        }
        let names = |q: &Question| q.by.iter().enumerate().map(|(i, d)| d.name.clone().unwrap_or_else(|| said(&d.expr, i))).collect::<BTreeSet<_>>();
        if names(a) != names(b) {
            return Ok(Some("the groups have other names".into()));
        }
        if let Some(why) = self.groups_equal(questions)? {
            return Ok(Some(why));
        }
        let mut both = vec![];
        for (s, q) in questions.iter().enumerate() {
            let g = self.group(&mut k, s, q)?;
            let here = At::Group(s, g);
            let having = match &q.having {
                Some(h) => self.truth(&mut k, &here, h)?.holds(),
                None => "true".into(),
            };
            let values = q.items.iter().enumerate().map(|(i, item)| Ok((item.name.clone().unwrap_or_else(|| said(&item.expr, i)), self.value(&mut k, &here, &item.expr)?))).collect::<Res<Vec<_>>>()?;
            both.push((having, values));
        }
        self.rows_equal(k, both)
    }

    /// The same row is there in both, and its values are the same.
    fn rows_equal(&mut self, mut k: Ask<'a>, both: Vec<(String, Vec<(String, V)>)>) -> Res<Option<String>> {
        let (a, b) = (&both[0], &both[1]);
        // columns that only one of them has are told by themselves
        let shared: Vec<(&String, &V, &V)> = a.1.iter().filter_map(|(n, x)| b.1.iter().find(|i| i.0 == *n).map(|(_, y)| (n, x, y))).collect();
        if shared.is_empty() {
            return Ok(Some("it has other columns".into()));
        }
        for (_, x, y) in &shared {
            k.close(&[*x]);
            k.close(&[*y]);
        }
        let mut equal = vec![];
        for (n, x, y) in shared {
            // a decimal and a float can hold one number; that the type is another one is said by itself
            let number = |ty: Ty| matches!(ty, Ty::Int | Ty::Dec | Ty::Float);
            if x.ty != y.ty && x.ty != Ty::Null && y.ty != Ty::Null && !(number(x.ty) && number(y.ty)) {
                return Ok(Some(format!("`{n}` is a {} and was a {}", y.ty.name(), x.ty.name())));
            }
            equal.push((n, implies(&b.0, &self.equal(&mut k, x, y)?)));
        }
        let goal = and([same(&a.0, &b.0)].into_iter().chain(equal.iter().map(|e| e.1.clone())));
        if self.follows(&mut k, &goal)? {
            return Ok(None);
        }
        // which one is it?
        if !self.follows(&mut k, &same(&a.0, &b.0))? {
            return Ok(Some("other rows may be shown".into()));
        }
        for (n, e) in equal {
            if !self.follows(&mut k, &e)? {
                return Ok(Some(format!("`{n}` may be another number")));
            }
        }
        Ok(Some("the solver gave up".into()))
    }

    /// A group is there where a row that counts belongs to it: the same groups for the same rows?
    fn groups_equal(&mut self, questions: [&'a Question; 2]) -> Res<Option<String>> {
        if questions[0].by.is_empty() {
            return Ok(None); // one row, always
        }
        let mut homes = vec![];
        for (s, q) in questions.iter().enumerate() {
            homes.push(self.grounds(s, q)?);
        }
        let shown = |v: &[(String, &'a Entity, Vec<X>)]| v.iter().map(|h| h.0.clone()).collect::<BTreeSet<_>>();
        if shown(&homes[0]) != shown(&homes[1]) {
            return Ok(Some("the groups come from other rows".into()));
        }
        for base in shown(&homes[0]) {
            let mut k = Ask::default();
            let first = homes[1].iter().find(|h| h.0 == base).expect("in both").1;
            let keys = self.any(&mut k, 1, first);
            let mut there = vec![];
            for (s, q) in questions.iter().enumerate() {
                let g = self.group(&mut k, s, q)?;
                let mut any = vec![];
                for (_, e, more) in homes[s].iter().filter(|h| h.0 == base).cloned().collect::<Vec<_>>() {
                    let r = self.row(&mut k, s, e, keys.clone(), 0)?;
                    let here = At::Row(s, e, r.clone());
                    let (when, per) = self.asked(s, &g, e)?;
                    let mut inside = vec![r.there.clone(), self.counts(&mut k, s, e, &r)?];
                    for x in when.iter().chain(&more) {
                        inside.push(self.truth(&mut k, &here, x)?.holds());
                    }
                    for (x, b) in per.iter().zip(&g.by) {
                        let v = self.value(&mut k, &here, x)?;
                        k.close(&[&v]);
                        inside.push(self.identical(&mut k, &v, &b.2)?);
                    }
                    any.push(and(inside));
                }
                there.push(or(any));
            }
            let goal = same(&there[0], &there[1]);
            if !self.follows(&mut k, &goal)? {
                return Ok(Some("other groups may be there".into()));
            }
        }
        Ok(None)
    }

    /// The rows that make a group exist, with conditions of their own.
    fn grounds(&mut self, side: usize, q: &'a Question) -> Res<Vec<(String, &'a Entity, Vec<X>)>> {
        let g = self.sides[side];
        let root = g.types.borrow().root(q).map_err(|f| f.title)?;
        let mut leaves = vec![];
        for x in q.items.iter().map(|i| &i.expr).chain(&q.having) {
            self.leaves(side, x, None, &mut leaves);
        }
        let mut homes: Vec<(&'a Entity, Vec<X>, bool)> = vec![];
        for (h, c) in &leaves {
            let special = c.at_last.is_some();
            // a level reads its own rows: those of its `where`
            let more: Vec<X> = c.filter.iter().filter(|_| special).cloned().collect();
            if !homes.iter().any(|o| o.0.name == h.name && o.2 == special && o.1.iter().map(canon).eq(more.iter().map(canon))) {
                homes.push((h, more, special));
            }
        }
        let place = |x: &X, home: &'a Entity| g.types.borrow().place(x, home, root).map_err(|f| f.title);
        let mut rooted = root.is_some_and(|r| homes.iter().any(|h| h.0.name == r.name && !h.2));
        if let Some(r) = root {
            for (h, ..) in homes.iter().filter(|h| h.0.name != r.name) {
                if let Ok(way) = crate::check::route(g.p, &h.name, &r.name) {
                    for d in &q.by {
                        let far = crate::check::map_paths(&place(&d.expr, r)?, &|p| way.iter().chain(p).cloned().collect());
                        rooted &= canon(&far) == canon(&place(&d.expr, h)?);
                    }
                }
            }
        }
        Ok(homes.into_iter().filter(|h| !rooted || root.is_some_and(|r| r.name == h.0.name) && !h.2).map(|(e, more, _)| (self.base(side, e), e, more)).collect())
    }
}

fn bottom_of<'a>(steps: &[Step<'a>]) -> &'a Entity {
    steps.last().expect("at least one").e
}

fn together(all: &[(String, Use)]) -> String {
    let one = |(c, u): &(String, Use)| {
        let t = if u.ty == Ty::Int { format!("(to_real {})", u.term) } else { u.term.clone() };
        if c == "1.0" { t } else { format!("(* {c} {t})") }
    };
    if let [a] = all { one(a) } else { format!("(+ {})", all.iter().map(one).collect::<Vec<_>>().join(" ")) }
}

fn remember(k: &mut Ask, f: &str, a: &str, r: &str) {
    let one = (f.to_string(), a.to_string(), r.to_string());
    if !k.calendar.contains(&one) {
        k.calendar.push(one);
    }
}

/// The type in which two values meet.
fn common(a: Ty, b: Ty) -> Res<Ty> {
    Ok(match (a, b) {
        _ if a == b => a,
        (Ty::Null, x) | (x, Ty::Null) => x,
        (Ty::Unknown, _) | (_, Ty::Unknown) => Ty::Unknown,
        (Ty::Int, Ty::Dec) | (Ty::Dec, Ty::Int) => Ty::Dec,
        _ if numeric(a) && numeric(b) => Ty::Float,
        (Ty::Date, Ty::Time) | (Ty::Time, Ty::Date) => Ty::Time,
        _ => return Err(format!("a {} stands beside a {}", a.name(), b.name())),
    })
}
