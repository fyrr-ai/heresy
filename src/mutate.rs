//! Small mistakes on purpose: would anybody notice? Every definition is changed in one place, the way a tired author would,
//! and the change goes through everything that stands between it and a reader: the checker, the agreed examples, the prover.
//! What is left is a measure for whoever writes the examples. It is no question to a person: an example that was written only
//! to catch a mistake says nothing about what the number should mean.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ast::*;
use crate::card::{self, Card};
use crate::check::{Checker, finish};
use crate::engine::Engine;
use crate::precedent;
use crate::prove::{Proof, Prover};
use crate::show::show;
use crate::db::Db;
use crate::sql::Gen;
use crate::world::moved;

pub struct Mutant {
    /// `each order`, `money`
    pub owner: String,
    pub name: String,
    pub was: String,
    pub now: String,
    program: Program,
}

pub enum Fate {
    /// the checker does not let it be written
    Refused,
    /// another way to say the same
    Same,
    /// an agreed example shows it
    Noticed,
    /// the solver found that it changes nothing
    Proven,
    /// no tiny database shows a difference
    Unseen,
    /// outputs that say something else, and the smallest rows
    Silent(Vec<String>, Option<Box<Card>>),
    Failed(String),
}

fn like(x: &X, e: E) -> X {
    X { e, span: x.span }
}

/// What a tired author could have written here instead.
fn slips(x: &X) -> Vec<X> {
    let mut out = vec![];
    let bin = |op, a: &X, b: &X| like(x, E::Bin(op, Box::new(a.clone()), Box::new(b.clone())));
    match &x.e {
        E::Bin(op, a, b) => {
            let other = match *op {
                "<" => "<=",
                "<=" => "<",
                ">" => ">=",
                ">=" => ">",
                "=" => "!=",
                "!=" => "=",
                "+" => "-",
                "-" => "+",
                "*" => "/",
                "/" => "*",
                "and" => "or",
                "or" => "and",
                _ => return out,
            };
            out.push(bin(other, a, b));
            if matches!(*op, "and" | "or") {
                out.extend([(**a).clone(), (**b).clone()]);
            }
            if matches!(*op, "-" | "/") {
                out.push(bin(op, b, a));
            }
        }
        E::Num(n) => out.push(like(x, E::Num(n.parse::<i64>().map_or_else(|_| format!("{n}5"), |i| (i + 1).to_string())))),
        E::Date(d) => out.push(like(x, E::Date(moved(d, 1)))),
        E::Bool(b) => out.push(like(x, E::Bool(!b))),
        E::Not(a) => out.push((**a).clone()),
        E::Neg(a) => out.push((**a).clone()),
        E::IsNull(a, no) => out.push(like(x, E::IsNull(a.clone(), !no))),
        E::Else(a, _) => out.push((**a).clone()),
        E::Until(a, day, b, by) => {
            out.push(like(x, E::Until(a.clone(), moved(day, 1), b.clone(), by.clone())));
            out.extend([(**a).clone(), (**b).clone()]);
        }
        E::Between(a, b, c) => {
            let day = |x: &X, op| like(x, E::Bin(op, Box::new(x.clone()), Box::new(like(x, E::Num("1".into())))));
            out.push(like(x, E::Between(a.clone(), Box::new(day(b, "+")), c.clone())));
            out.push(like(x, E::Between(a.clone(), b.clone(), Box::new(day(c, "-")))));
        }
        E::In(a, list, no, not) => {
            for i in (0..list.len()).filter(|_| list.len() > 1) {
                let mut rest = list.clone();
                let one = rest.remove(i);
                // in a list with two sides it goes to the other one
                let mut not = not.clone();
                if let (E::Text(t), false) = (&one.e, not.is_empty()) {
                    not.push(t.clone());
                }
                out.push(like(x, E::In(a.clone(), rest, *no, not)));
            }
            for i in (0..not.len()).filter(|_| not.len() > 1) {
                let mut rest = not.clone();
                let one = rest.remove(i);
                if one == OTHER {
                    continue;
                }
                out.push(like(x, E::In(a.clone(), list.iter().cloned().chain([like(x, E::Text(one))]).collect(), *no, rest)));
            }
            if not.is_empty() {
                out.push(like(x, E::In(a.clone(), list.clone(), !no, vec![])));
            }
        }
        E::Case(whens, other) => {
            for i in (0..whens.len()).filter(|_| whens.len() > 1 || other.is_some()) {
                let mut rest = whens.clone();
                rest.remove(i);
                out.push(match (&rest[..], other) {
                    ([], Some(o)) => (**o).clone(),
                    _ => like(x, E::Case(rest, other.clone())),
                });
            }
            if whens.len() > 1 {
                let mut turned = whens.clone();
                (turned[0].1, turned[1].1) = (whens[1].1.clone(), whens[0].1.clone());
                out.push(like(x, E::Case(turned, other.clone())));
            }
        }
        E::Call(c) => {
            let with = |f: &dyn Fn(&mut Call)| {
                let mut c = c.clone();
                f(&mut c);
                like(x, E::Call(c))
            };
            let other = match c.name.as_str() {
                "min" => "max",
                "max" => "min",
                "first" => "last",
                "last" => "first",
                "avg" => "max",
                "greatest" => "least",
                "least" => "greatest",
                "next" => "previous",
                "week" => "month",
                "month" => "week",
                "floor" => "ceil",
                "ceil" => "floor",
                _ => "",
            };
            if !other.is_empty() {
                out.push(with(&|c| c.name = other.into()));
            }
            if c.distinct {
                out.push(with(&|c| (c.distinct, c.args) = (false, vec![])));
            }
            if c.filter.is_some() {
                out.push(with(&|c| c.filter = None));
            }
            if c.at_last.is_some() {
                out.push(with(&|c| c.at_last = None));
            }
            if let Some((_, by)) = c.per.as_ref().filter(|p| !p.1.is_empty()) {
                let turned: Vec<(X, bool)> = by.iter().map(|(x, d)| (x.clone(), !d)).collect();
                out.push(with(&|c| c.per.as_mut().expect("one").1 = turned.clone()));
            }
            if matches!(c.name.as_str(), "abs" | "round" | "complete") {
                out.extend(c.args.first().cloned());
            }
        }
        _ => (),
    }
    out
}

/// Every part of an expression, with the way to it.
fn sites(x: &X, way: &mut Vec<usize>, f: &mut dyn FnMut(&X, &[usize])) {
    f(x, way);
    for (i, y) in x.parts().into_iter().enumerate() {
        way.push(i);
        sites(y, way, f);
        way.pop();
    }
}

fn put(x: &mut X, way: &[usize], new: X) {
    match way.split_first() {
        None => *x = new,
        Some((i, rest)) => put(x.parts_mut().swap_remove(*i), rest, new),
    }
}

/// The expressions that decide about numbers, each with a hand that finds it again in a copy.
type Hand = Box<dyn Fn(&mut Program) -> &mut X>;

fn places(p: &Program) -> Vec<(String, String, X, Hand)> {
    let mut out: Vec<(String, String, X, Hand)> = vec![];
    for (i, e) in p.entities.iter().enumerate() {
        let owner = format!("each {}", e.name);
        for (j, a) in e.attrs.iter().enumerate() {
            out.push((owner.clone(), a.name.clone(), a.expr.clone(), Box::new(move |p| &mut p.entities[i].attrs[j].expr)));
        }
        for (j, r) in e.rules.iter().enumerate() {
            out.push((owner.clone(), "counts when".into(), r.clone(), Box::new(move |p| &mut p.entities[i].rules[j])));
        }
        if let From::Source { only: Some(x), .. } | From::Pair { only: x, .. } = &e.from {
            out.push((
                owner.clone(),
                "where".into(),
                x.clone(),
                Box::new(move |p| match &mut p.entities[i].from {
                    From::Source { only: Some(x), .. } | From::Pair { only: x, .. } => x,
                    _ => unreachable!("it was there"),
                }),
            ));
        }
        for (j, l) in e.links.iter().enumerate() {
            for (k, x) in l.on.iter().enumerate() {
                out.push((owner.clone(), format!("-> {}", l.name), x.clone(), Box::new(move |p| &mut p.entities[i].links[j].on[k])));
            }
        }
    }
    for (i, m) in p.measures.iter().enumerate() {
        out.push((if m.entity.is_empty() { "all".into() } else { format!("each {}", m.entity) }, m.name.clone(), m.expr.clone(), Box::new(move |p| &mut p.measures[i].expr)));
    }
    for (i, o) in p.outputs.iter().enumerate() {
        for (j, x) in o.question.items.iter().enumerate().filter(|(_, x)| x.name.is_some()) {
            out.push((o.name.clone(), x.name.clone().unwrap_or_default(), x.expr.clone(), Box::new(move |p| &mut p.outputs[i].question.items[j].expr)));
        }
        if let Some(x) = &o.question.only {
            out.push((o.name.clone(), "where".into(), x.clone(), Box::new(move |p| p.outputs[i].question.only.as_mut().expect("it was there"))));
        }
        if let Some(x) = &o.question.having {
            out.push((o.name.clone(), "having".into(), x.clone(), Box::new(move |p| p.outputs[i].question.having.as_mut().expect("it was there"))));
        }
    }
    out
}

/// `raw`: the program as it was read. How many definitions there are, and every slip in one of them.
pub fn mutants(raw: &Program) -> (usize, Vec<Mutant>) {
    let mut out = vec![];
    let places = places(raw);
    for (owner, name, x, hand) in &places {
        let mut found = vec![];
        sites(x, &mut vec![], &mut |y, way| found.extend(slips(y).into_iter().map(|n| (show(y), show(&n), way.to_vec(), n))));
        for (was, now, way, new) in found.into_iter().filter(|f| f.0 != f.1) {
            let mut program = raw.clone();
            put(hand(&mut program), &way, new);
            if name == "counts when"
                && let Some(e) = program.entities.iter_mut().find(|e| format!("each {}", e.name) == *owner)
            {
                e.counts = None;
                std::mem::take(&mut e.rules).into_iter().for_each(|r| e.rule(r));
            }
            out.push(Mutant { owner: owner.clone(), name: name.clone(), was, now, program });
        }
    }
    (places.len(), out)
}

fn fate(right: &Program, m: &Mutant, d: Db, lenient: bool) -> Result<Fate, String> {
    let mut p = m.program.clone();
    if finish(&mut p).is_err() {
        return Ok(Fate::Refused);
    }
    (p.now, p.unsaid) = (right.now.clone(), right.unsaid);
    let mut c = Checker::new(&p);
    if !c.all().iter().all(|f| lenient && matches!(f.rule, Some("gap" | "same-rows"))) || !lenient && !c.strict().is_empty() {
        return Ok(Fate::Refused);
    }
    let p = crate::check::kept(p);
    let right = crate::check::kept(right.clone());
    let (mut a, mut b) = (Gen::new(right, d), Gen::new(p, d));
    let ch = card::changed(&mut a, &mut b).map_err(|f| f.title)?;
    if ch.changed.is_empty() {
        return Ok(Fate::Same);
    }
    let engine = Engine::small(d, p);
    if !p.examples.is_empty()
        && !precedent::broken(&mut b, &engine)?.is_empty()
    {
        return Ok(Fate::Noticed);
    }
    let sure = Prover::new(vec![&a, &b]).is_some_and(|mut p| ch.changed.iter().all(|c| matches!(p.same(c.old, c.new), Proof::Proven)));
    if sure {
        return Ok(Fate::Proven);
    }
    let names: Vec<String> = ch.changed.iter().map(|c| c.name.clone()).collect();
    if ch.seen().is_empty() {
        return Ok(Fate::Silent(names, None));
    }
    Ok(match card::cards(&mut a, &mut b, ch.seen(), &engine, 4_000, 0)?.pop() {
        Some(c) => Fate::Silent(names, Some(Box::new(c))),
        None => Fate::Unseen,
    })
}

/// What becomes of each of them; several at a time.
pub fn fates(right: &Program, all: &[Mutant], d: Db, lenient: bool) -> Vec<Fate> {
    let next = AtomicUsize::new(0);
    let n = std::thread::available_parallelism().map_or(2, |n| (n.get() / 3).clamp(1, 6));
    let mut out: Vec<(usize, Fate)> = std::thread::scope(|s| {
        let work: Vec<_> = (0..n)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(m) = all.get(i) else { return mine };
                        mine.push((i, fate(right, m, d, lenient).unwrap_or_else(Fate::Failed)));
                    }
                })
            })
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    out.sort_by_key(|f| f.0);
    out.into_iter().map(|f| f.1).collect()
}

pub fn text(places: usize, all: &[Mutant], fates: &[Fate], rows: bool) -> String {
    let many = |f: &dyn Fn(&Fate) -> bool| fates.iter().filter(|x| f(x)).count();
    let (refused, noticed, silent) = (many(&|f| matches!(f, Fate::Refused)), many(&|f| matches!(f, Fate::Noticed)), many(&|f| matches!(f, Fate::Silent(..))));
    let mut s = format!("{} small mistakes, one at a time, in {places} definitions\n", all.len());
    let mut line = |n: usize, words: &str| s += &if n == 0 { String::new() } else { format!("{n:>6} {words}\n") };
    line(refused, "cannot be written: the checker refuses them");
    line(noticed, "are noticed by an agreed example");
    line(many(&|f| matches!(f, Fate::Same)), "say the same in other words");
    line(many(&|f| matches!(f, Fate::Proven)), "change nothing: proven");
    line(many(&|f| matches!(f, Fate::Unseen)), "show no difference in thousands of tiny databases");
    let why = fates.iter().find_map(|f| if let Fate::Failed(e) = f { e.lines().next() } else { None }).unwrap_or_default();
    line(many(&|f| matches!(f, Fate::Failed(_))), &format!("could not be tried: {why}"));
    line(silent, "would pass, and no example says anything:");
    let mut place = String::new();
    for (m, f) in all.iter().zip(fates) {
        let Fate::Silent(outputs, card) = f else { continue };
        let here = format!("{} {}", m.owner, m.name);
        if here != place {
            s += &format!("\n  {here}\n");
            place = here;
        }
        s += &format!("    `{}` instead of `{}` moves {}\n", m.now, m.was, outputs.join(", "));
        if let Some(c) = card.as_ref().filter(|_| rows) {
            s += &c.text("        ", 1, true);
        }
    }
    s
}
