//! What the old program held back and the new one lets through. A guard that is gone moves no number of a database that both
//! programs accept, so nothing else would tell. A program is weaker when there are rows on which the old one stops and the
//! new one publishes: not when a line is missing, but also when every line is still there and never sees the bad row.

use std::collections::BTreeSet;

use crate::ast::*;
use crate::card::{self, Card};
use crate::engine::Engine;
use crate::prove::{Proof, Prover};
use crate::db::Db;
use crate::sql::Gen;
use crate::world::guards;

#[derive(Default)]
pub struct Passes {
    /// promises about a source that are gone or wider than before
    pub facts: Vec<String>,
    /// a guard, and the smallest rows that it stopped and that go on now
    pub shown: Vec<(String, Card)>,
    /// guards that are said in another way: no tiny database gets through, and why nobody could prove it
    pub open: Vec<(String, String)>,
}

impl Passes {
    pub fn weaker(&self) -> bool {
        !self.facts.is_empty() || !self.shown.is_empty()
    }
    pub fn text(&self, margin: &str) -> String {
        let mut s: String = self.facts.iter().map(|f| format!("{margin}{f}\n")).collect();
        for (words, card) in &self.shown {
            s += &format!("{margin}{words}\n{}", card.text(&format!("{margin}    "), 3, false).replace("no row → ", ""));
            if card.outputs.is_empty() {
                s += &format!("{margin}    goes on, and no table shows it\n");
            }
        }
        s
    }
}

/// A rule about numbers that is gone or lets more through, a month that may move further than before.
fn numbers(old: &Program, new: &Program, out: &mut Vec<String>) {
    let size = |c: &Claim| c.within.as_ref().map_or((0.0, true), |(n, p)| (n.parse::<f64>().unwrap_or(0.0), *p));
    let said = |c: &Claim| c.within.as_ref().map_or("nothing".to_string(), |(n, p)| format!("{n}{}", if *p { " %" } else { "" }));
    for c in &old.claims {
        let name = c.text();
        let Some(n) = new.claims.iter().find(|n| n.text() == name) else {
            out.push(format!("`{name}`: nobody asks this any more"));
            continue;
        };
        let ((was, a), (is, b)) = (size(c), size(n));
        // percent and an amount cannot be compared, unless one of them is nothing
        if is > was && (a == b || was == 0.0) || a != b && was > 0.0 && is > 0.0 {
            out.push(format!("`{name}`: both sides may be {} apart, before {}", said(n), said(c)));
        }
        if n.after > c.after {
            out.push(format!("`{name}`: it is asked {} days later, before {}", n.after, c.after));
        }
        let only = |c: &Claim| c.question.only.as_ref().map(crate::show::canon);
        if only(c) != only(n) && only(n).is_some() {
            out.push(format!("`{name}`: it is asked about some rows only"));
        }
    }
    for (o, n) in old.outputs.iter().filter_map(|o| new.outputs.iter().find(|n| n.name == o.name).map(|n| (o, n))) {
        let of = |o: &Output| o.closes.clone().unwrap_or(Closes { after: 35, moves: "1".into() });
        let (was, is) = (of(o), of(n));
        let far = |c: &Closes| c.moves.parse::<f64>().unwrap_or(0.0);
        if far(&is) > far(&was) {
            out.push(format!("{}: a month that is over may move by {} %, before {} %", o.name, is.moves, was.moves));
        }
        if is.after > was.after {
            out.push(format!("{}: a month is over after {} days, before after {}", o.name, is.after, was.after));
        }
    }
}

/// Keys of a source of which a second row stops a run.
fn single(p: &Program, source: &str) -> Vec<Vec<String>> {
    let things: Vec<&Entity> = p.entities.iter().filter(|e| matches!(&e.from, From::Source { name, .. } if name == source)).collect();
    let said = p.source(source).filter(|s| things.is_empty() && !s.key.is_empty()).map(|s| s.key.clone());
    things.iter().filter(|e| matches!(&e.from, From::Source { latest: None, .. })).map(|e| e.key.clone()).chain(said).collect()
}

/// Rules with the same words, asked about other numbers than before: `where paid` is gone from a measure that both sides use.
fn other_numbers<'a>(old: &Gen<'a>, new: &Gen<'a>, d: Db, out: &mut Passes) -> Result<(), String> {
    let twins: Vec<(&Claim, &Claim)> = old.p.claims.iter().filter_map(|c| new.p.claims.iter().find(|n| n.text() == c.text()).map(|n| (c, n))).filter(|(c, n)| old.asked_meaning(&c.question).ok() != new.asked_meaning(&n.question).ok()).collect();
    if twins.is_empty() {
        return Ok(());
    }
    // both sides of a rule, as if somebody read them in a table
    let shown = |p: &Program, claims: Vec<&Claim>| {
        let table = |c: &Claim| {
            let mut question = c.question.clone();
            question.items.truncate(2);
            question.items.iter_mut().zip(["left side", "right side"]).for_each(|(i, n)| i.name = Some(n.into()));
            Output { kind: Kind::Table, name: c.text(), question, stored: None, closes: None, span: c.span }
        };
        Program { outputs: claims.into_iter().map(table).collect(), claims: vec![], examples: vec![], ..p.clone() }
    };
    let (a, b) = (shown(old.p, twins.iter().map(|t| t.0).collect()), shown(new.p, twins.iter().map(|t| t.1).collect()));
    let s = crate::review::moved(&a, &b, d)?;
    out.facts.extend(s.other.iter().map(|n| format!("`{n}`: the words are the same, and it is asked about other numbers than before")));
    out.open.extend(s.open.into_iter().chain(s.blind).map(|(n, why)| (format!("`{n}`"), why)));
    Ok(())
}

/// What a person would say about a description that promises less than before.
fn facts(old: &Program, new: &Program) -> Vec<String> {
    let mut out = vec![];
    for (s, t) in old.sources.iter().filter_map(|s| new.source(&s.name).map(|t| (s, t))) {
        for (c, k) in s.columns.iter().filter_map(|c| t.columns.iter().find(|k| k.name == c.name).map(|k| (c, k))) {
            let name = format!("{}.{}", s.name, c.name);
            match (c.values.as_ref().filter(|_| !c.open), k.values.as_ref().filter(|_| !k.open)) {
                (Some(known), None) => out.push(format!("{name}: any value goes on, before only {}", known.join(", "))),
                (Some(known), Some(now)) => {
                    let more: Vec<&String> = now.iter().filter(|v| !known.contains(v)).collect();
                    if !more.is_empty() {
                        out.push(format!("{name}: `{}` goes on, before it stopped", more.iter().map(|v| v.as_str()).collect::<Vec<_>>().join("`, `")));
                    }
                }
                _ => (),
            }
            let text = c.ty == "text" && c.values.is_none();
            if !c.optional && k.optional {
                out.push(format!("{name}: a row without it goes on, before it stopped"));
            } else if !c.null && k.null {
                out.push(format!("{name}: a row with NULL in it goes on, before it stopped"));
            } else if text && !c.blank && k.blank {
                out.push(format!("{name}: a row with an empty text in it goes on, before it stopped"));
            }
            if matches!(c.means, Some(Means::Unknown)) && k.optional && !matches!(k.means, Some(Means::Unknown)) {
                out.push(format!("{name}: a row without it goes on, before it waited"));
            }
            if c.unit.is_some() && k.unit.is_none() {
                out.push(format!("{name}: nobody looks for a jump of its size any more, it has no unit"));
            }
        }
        let over = |p: &Program| p.entities.iter().any(|e| match &e.from {
            From::Source { name, .. } => *name == s.name,
            From::Sql { own, .. } => own.sources().contains(&s.name),
            From::Pair { .. } => false,
        });
        for key in single(old, &s.name).iter().filter(|k| over(new) && !single(new, &s.name).iter().any(|n| n.iter().all(|c| k.contains(c)))) {
            let last = new.entities.iter().find_map(|e| match &e.from {
                From::Source { name, latest: Some(v), .. } if *name == s.name && e.key.iter().all(|c| key.contains(c)) => Some(format!(", and the latest by {v} counts")),
                _ => None,
            });
            out.push(format!("{}: several rows with one {} go on{}; before they stopped", s.name, key.join(", "), last.unwrap_or_default()));
        }
        match (&s.arrives, &t.arrives) {
            (Some(a), None) => out.push(format!("{}: nobody knows any more when a row arrived (before `{a}`): an empty load, a jump or a silence goes on", s.name)),
            (Some(a), Some(b)) if a != b => out.push(format!("{}: `{b}` says what is new, before `{a}`: a row with an old `{b}` is not seen by a refresh", s.name)),
            _ => (),
        }
    }
    // what is not there yet, or is too old to be taken for the present
    for (e, f) in old.entities.iter().filter_map(|e| new.entity(&e.name).map(|f| (e, f))) {
        for (l, k) in e.links.iter().filter_map(|l| f.links.iter().find(|k| k.name == l.name).map(|k| (l, k))) {
            let name = format!("{} -> {}", e.name, l.name);
            if l.absent == Absent::Wait && !matches!(k.absent, Absent::Wait | Absent::Never) {
                out.push(format!("{name}: a row without it goes on, before it waited"));
            }
            let late = |l: &Link| if l.absent == Absent::Wait { l.patience.unwrap_or(3) } else { 0 };
            if late(l) > 0 && late(k) > late(l) {
                out.push(format!("{name}: a row that waits is told after {} days, before after {}", late(k), late(l)));
            }
            let days = |l: &Link| l.as_of.as_ref().map(|_| l.oldest.flatten().unwrap_or(u32::MAX));
            if let (Some(was), Some(is)) = (days(l), days(k))
                && is > was
            {
                out.push(format!("{name}: one that is more than {was} days old goes on, before it was not there"));
            }
        }
    }
    numbers(old, new, &mut out);
    out
}

/// Everything that the old program stopped and the new one publishes, on the smallest rows.
pub fn passes<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>, engine: &Engine) -> Result<Passes, String> {
    let mut out = Passes { facts: facts(old.p, new.p), ..Passes::default() };
    other_numbers(old, new, engine.d, &mut out)?;
    // the same words about the same rows need no second look
    let kept: BTreeSet<String> = guards(new.p).iter().map(|g| new.guard_meaning(g)).collect();
    let changed: Vec<_> = guards(old.p).into_iter().filter(|g| !kept.contains(&old.guard_meaning(g))).collect();
    if changed.is_empty() {
        return Ok(out);
    }
    let proofs: Vec<Proof> = {
        let mut p = Prover::new(vec![old, new]);
        changed.iter().map(|g| p.as_mut().map_or(Proof::Open("there is no solver here".into()), |p| p.held(g))).collect()
    };
    for (g, proof) in changed.iter().zip(proofs) {
        let Proof::Open(why) = proof else { continue };
        match card::passing(old, new, g, engine)? {
            Some(card) => out.shown.push((g.words.clone(), card)),
            None => out.open.push((g.words.clone(), why)),
        }
    }
    Ok(out)
}
