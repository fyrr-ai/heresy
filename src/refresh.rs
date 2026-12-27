//! Keeping stored tables equal to their definitions after a change of any input.
//!
//! One rule carries everything: find the keys whose value may have changed, by looking at the changed rows of *every* input
//! in their old and their new version; compute those keys again from the present state; write only rows that differ.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::ast::*;
use crate::check::{Checker, Found, Ty, days_between, find, first_name, map_paths, without, way};
use crate::db::{Act, Db, Kept, Seen, Write};
use crate::fault::Result;
use crate::show::{canon, fingerprint};
use crate::sql::{Asked, Col, Gen, Node, Only, at, column_name, conjuncts, hides, in_key, ours, paths_of, q, speaks_of_day};

pub const HOUSE: &str = "_kept";
/// What a rule about numbers, or a month that was over, says when it stops the run: a column, and the error that ends the script.
pub const HELD: &str = "held__";
pub const STOPPED: &str = "a rule stopped this run";

pub struct Plan<'a> {
    pub outs: Vec<Out<'a>>,
    /// in the order in which they must be made; indexes into `Gen::nodes`
    pub steps: Vec<Step>,
}

pub struct Out<'a> {
    pub o: &'a Output,
    pub asked: Asked,
    /// columns with the fingerprints of what they mean
    pub cols: Vec<(String, String)>,
    pub clock: bool,
    /// made from other stored outputs: read them, they are small; the question, and their names
    pub over: Option<(String, Vec<String>)>,
    pub stored: Option<Kept>,
    /// sources behind the objects of the engine that its numbers ask
    pub behind: BTreeSet<String>,
}

/// How one stored entity finds the rows that may have changed.
pub struct Step {
    pub node: usize,
    pub key: Vec<String>,
    pub cols: Vec<(String, String)>,
    pub causes: Vec<Cause>,
    /// why it can only be made whole
    pub whole: Option<String>,
    /// values over siblings: the groups that must be complete
    pub groups: Vec<Vec<X>>,
    /// sources that it reads itself, not through something stored
    pub direct: BTreeSet<String>,
    /// what somebody should know about it
    pub note: Option<String>,
}

impl Step {
    /// Is it stored already, with the same meaning?
    pub fn known(&self, m: &Memory, table: &str) -> bool {
        m.made.get(table).is_some_and(|had| self.cols.iter().all(|c| had.iter().any(|h| h.1 == c.1)))
    }
}

pub enum Cause {
    /// new rows of the entity's own source
    Rows { source: String },
    /// the same entity in the round before
    Round { node: usize, groups: Vec<Vec<X>> },
    /// a partner changed: rows whose link key is among the changed ones
    Partner { link: String, keys: Vec<X>, as_of: Option<X>, from: Changed },
    /// a row of either side of a pair changed, or the present time that decides about pairs: the pairs it had, and the pairs it has now
    Pairs { sides: Vec<usize>, clock: bool },
    /// one of many children changed: the parent it points to, before or after
    Child { node: usize, keys: Vec<X> },
    /// it got later: rows whose value is another one at the new time, tried on what is stored of them
    Clock { values: Vec<String> },
    /// something that a text of SQL reads: what a change there changes here, nobody knows
    Text { sources: BTreeSet<String>, nodes: BTreeSet<usize>, clock: bool },
    /// the text promises: a changed row there changes only rows here that have the same values. `node`: where it is stored, if it is a thing
    Follow { input: String, node: Option<usize>, by: Vec<X>, names: Vec<String> },
}

/// Values by which something has changed that a text follows.
pub struct Followed {
    /// what they are called here
    pub names: Vec<String>,
    /// a SELECT of them
    pub values: String,
    /// everything that the text follows by these names needs no other rows than these
    inputs: Vec<(String, Vec<X>)>,
}

/// The changed partners.
pub enum Changed {
    /// kept in this node; only these values of it are used
    Stored(usize, Vec<X>),
    /// not kept: what is asked of it, and the sources that this comes from
    Arrived { entity: String, values: Vec<X>, from: BTreeSet<String> },
}

/// How far a source was read: its newest arrival, the rows (or things) before it, the rows with that very time.
#[derive(Clone, Debug, Default)]
pub struct End {
    /// the column that says when a row arrived
    pub by: String,
    pub upto: String,
    pub before: u64,
    pub at: u64,
    /// the last rows of it, from this arrival on, and a fingerprint of what they say: a row that is changed in place keeps its arrival
    pub since: String,
    pub print: String,
}

impl<'a> Gen<'a> {
    /// Decide what must be stored so that every table can follow any change.
    pub fn plan(&mut self) -> Result<Plan<'a>> {
        let mut outs = vec![];
        let mut needs: BTreeMap<String, Vec<X>> = BTreeMap::new();
        let mut open: Vec<(String, X)> = vec![];
        let mut tables: Vec<(&'a Output, Option<(String, Vec<String>)>)> = vec![];
        for o in self.p.outputs.iter().filter(|o| o.stored()) {
            if !crate::groups::asks(&o.question) {
                tables.push((o, None));
                continue;
            }
            // the groups and the coarser groups are kept, what is asked of them is read from there
            let parts = self.parts(&o.question)?;
            let mut names = vec![];
            for (i, part) in parts.questions.iter().enumerate() {
                let name = format!("{HOUSE}.g{i}_{}", crate::native::flat_name(&o.name));
                names.push(name.clone());
                tables.push((crate::check::kept(Output { kind: Kind::Table, name, question: (*part).clone(), stored: None, closes: None, span: o.span }), None));
            }
            tables.push((o, Some((parts.sql, names))));
        }
        for (o, over) in tables {
            let asked = self.question(&o.question, None)?;
            for r in &asked.reads {
                open.extend(self.needed(r));
            }
            // a row that reads the present time says itself when it changed; a number that reads it does not
            let mut clock = o.question.items.iter().map(|i| &i.expr).chain(&o.question.having).any(|x| self.number_reads_now(x));
            let mut objects = BTreeSet::new();
            o.question.items.iter().map(|i| &i.expr).chain(&o.question.having).for_each(|x| self.objects_of_number(x, &mut objects));
            let behind = self.p.behind_objects(&objects.into_iter().collect::<Vec<_>>());
            clock |= behind.as_ref().is_none_or(|b| b.iter().any(|s| self.p.source(s).is_none_or(|s| s.arrives.is_none())));
            let cols = self.prints(&o.question, &asked);
            let own = |w: &str| asked.dims.iter().chain(&asked.numbers).find(|c| *c == w).map(|c| q(c));
            let stored = self.said_for_it(&o.stored).and_then(|s| self.d.kept(s, &asked.dims.iter().map(|d| q(d)).collect::<Vec<_>>(), &own));
            outs.push(Out { o, asked, cols, clock, over, stored, behind: behind.unwrap_or_default() });
        }
        for c in &self.p.claims {
            open.extend(self.question(&c.question, None)?.reads.iter().flat_map(|r| self.needed(r)));
        }
        for (e, _) in &open {
            needs.entry(e.clone()).or_default();
        }
        while let Some((name, x)) = open.pop() {
            let e = self.entity(&name);
            let before = needs.len();
            if let From::Sql { own, follows, .. } = &e.from
                && needs.get(&name).is_none_or(Vec::is_empty)
            {
                // the text reads what is kept, and what it follows says by which values it has changed
                for question in own.questions() {
                    for r in self.question(question, None)?.reads {
                        needs.entry(r.home.clone()).or_default();
                        open.extend(self.needed(&r));
                    }
                }
                for f in follows {
                    let (by, names) = by_name(f);
                    open.extend(names.iter().map(|n| (name.clone(), at(e.span, &[n]))));
                    if self.p.entity(&f.input).is_some() {
                        open.extend(by.into_iter().map(|x| (f.input.clone(), x)));
                    }
                }
            }
            if let From::Pair { a, b, only } = &e.from
                && needs.get(&name).is_none_or(Vec::is_empty)
            {
                for side in [a, b].into_iter().filter(|s| *s != "day") {
                    needs.entry(side.clone()).or_default();
                    open.extend(self.side(only, side).into_iter().map(|x| (side.clone(), x)));
                }
            }
            let list = needs.entry(name.clone()).or_default();
            if list.iter().any(|y| canon(y) == canon(&x)) {
                continue;
            }
            if list.is_empty() {
                open.extend(e.key.iter().map(|k| (name.clone(), at(e.span, &[k]))));
                open.extend(self.counted(e).map(|c| (name.clone(), c)));
                // what its place on the disk is decided by
                open.extend(self.places(e).into_iter().map(|w| (name.clone(), at(e.span, &[&w]))));
            }
            needs.get_mut(&name).expect("just made").push(x.clone());
            if self.info(&x, e).is_ok_and(|i| i.clock) {
                let mut still = vec![];
                self.without_now(&x, e, &mut still);
                open.extend(still.into_iter().map(|y| (name.clone(), y)));
            }
            let kept: BTreeSet<String> = needs.keys().cloned().collect();
            self.dependencies(&x, e, &kept, &mut open);
            // its own values beside those of others: `is_open and due < max(payment.paid_on)`
            let mut lower = vec![];
            if let Some(round) = self.info(&x, e).ok().map(|i| i.level).filter(|l| *l > 0) {
                self.below(&x, e, round, &mut lower)?;
            }
            open.extend(lower.into_iter().map(|y| (name.clone(), y)));
            // a child that is summed up must be stored too; then links to it change their minds
            for (n, _) in &open {
                needs.entry(n.clone()).or_default();
            }
            if needs.len() > before {
                for (n, xs) in needs.clone() {
                    let e = self.entity(&n);
                    let kept: BTreeSet<String> = needs.keys().cloned().collect();
                    for x in xs {
                        self.dependencies(&x, e, &kept, &mut open);
                    }
                }
            }
        }
        // one stored relation per entity and round
        self.nodes.clear();
        let mut nodes = vec![];
        for (name, xs) in &needs {
            let e = self.entity(name);
            let mut cols: Vec<Col> = vec![];
            for k in e.key.iter().map(|k| at(e.span, &[k])).chain(xs.iter().cloned()) {
                if cols.iter().any(|c| canon(&c.x) == canon(&k)) {
                    continue;
                }
                let i = self.info(&k, e)?;
                // a stored column is called by what it says, not by its place
                let mut n = if matches!(k.e, E::Path(_)) { column_name(&k, 0) } else { format!("x_{}", &fingerprint(&canon(&k))[..8]) };
                while cols.iter().any(|c| c.name.eq_ignore_ascii_case(&n)) {
                    n += "_";
                }
                cols.push(Col { name: n, x: k, level: i.level });
            }
            let rounds: BTreeSet<usize> = cols.iter().map(|c| c.level).chain([0]).collect();
            let places = self.places(e);
            for r in rounds {
                let cols: Vec<Col> = cols.iter().filter(|c| c.level <= r).cloned().collect();
                let col = |w: &str| cols.iter().find(|c| canon(&c.x) == canon(&at(e.span, &[w]))).map(|c| q(&c.name));
                // an early round may not know yet by what the last one is sorted
                let stored = self.said_for_it(&e.stored).filter(|_| places.iter().all(|w| col(w).is_some())).and_then(|s| self.d.kept(s, &e.key.iter().map(|k| col(k).expect("the key")).collect::<Vec<_>>(), &col));
                nodes.push(Node { entity: name.clone(), level: r, table: format!("{HOUSE}.{name}_{r}"), cols, stored });
            }
        }
        self.nodes = nodes;
        let mut steps = vec![];
        let mut made = BTreeSet::new();
        for i in 0..self.nodes.len() {
            self.order(i, &mut vec![], &mut made, &mut steps)?;
        }
        Ok(Plan { outs, steps })
    }

    /// What is read of a thing. Who only counts its rows reads its key.
    fn needed(&self, r: &crate::sql::Read) -> Vec<(String, X)> {
        let key = || self.entity(&r.home).key.first().map(|k| at(self.entity(&r.home).span, &[k])).into_iter().collect();
        let all: Vec<X> = if r.need.is_empty() { key() } else { r.need.clone() };
        all.into_iter().map(|x| (r.home.clone(), x)).collect()
    }

    /// `stored click"""..."""`, where this is ClickHouse.
    fn said_for_it<'o>(&self, stored: &'o Option<Own>) -> Option<&'o Own> {
        stored.as_ref().filter(|s| s.engine == self.d.about().word)
    }

    /// The values that `stored` speaks of.
    fn places(&self, e: &'a Entity) -> Vec<String> {
        self.said_for_it(&e.stored).map(|s| self.d.storage_columns(s, &|w| matches!(find(self.p, e, w), Some(Found::Column(_) | Found::Attr(_))))).unwrap_or_default()
    }

    /// Each column of an output with a fingerprint of its meaning: rows, groups and conditions included, names left out.
    fn prints(&self, q: &'a Question, asked: &Asked) -> Vec<(String, String)> {
        let homes: Vec<String> = asked.reads.iter().map(|r| format!("{} by {}", self.rows_meaning(self.entity(&r.home)), r.dims.iter().map(|x| self.meaning(x, self.entity(&r.home))).collect::<Vec<_>>().join(","))).collect();
        let only: Vec<String> = asked.reads.iter().flat_map(|r| q.only.iter().map(|x| self.types.borrow().place(x, self.entity(&r.home), self.types.borrow().root(q).ok().flatten()).map(|x| self.meaning(&x, self.entity(&r.home))).unwrap_or_default())).collect();
        let having: Vec<String> = q.having.iter().map(|x| self.number_meaning(x, None)).collect();
        let around = format!("{}|{}|{}", homes.join(";"), only.join(";"), having.join(";"));
        let dims = asked.dims.iter().enumerate().map(|(i, n)| (n.clone(), asked.reads.iter().map(|r| r.dims.get(i).map(|x| self.meaning(x, self.entity(&r.home))).unwrap_or_default()).collect::<Vec<_>>().join(";")));
        let numbers = asked.numbers.iter().zip(&q.items).map(|(n, i)| (n.clone(), self.number_meaning(&i.expr, None)));
        dims.chain(numbers).map(|(n, m)| (n, fingerprint(&format!("{around}|{m}")))).collect()
    }

    /// Two outputs with one fingerprint hold the same rows, however their definitions are written.
    pub fn print(&self, o: &'a Output) -> Result<String> {
        self.asked_meaning(&o.question)
    }

    pub fn asked_meaning(&self, question: &'a Question) -> Result<String> {
        let asked = self.question(question, None)?;
        // every column by its name, in its place, with its own meaning: what is read as a whole does not say which column shows it
        let columns = if let Some(thing) = &question.each {
            let e = self.entity(thing);
            // a row that does not count is not listed
            let around = format!("{}|{:?}", self.counted_meaning(e), question.only.as_ref().map(|x| self.meaning(x, e)));
            let items = self.types.borrow().listed_items(question, e);
            items.into_iter().map(|i| (i.name.unwrap_or_default(), format!("{around}|{}", self.meaning(crate::check::kept(i.expr), e)))).collect()
        } else {
            self.prints(question, &asked)
        };
        Ok(fingerprint(&columns.into_iter().map(|(n, m)| format!("{n}={m}")).collect::<Vec<_>>().join("|")))
    }

    /// What the condition of a pair asks of one side, its key included.
    fn side(&self, only: &X, side: &str) -> Vec<X> {
        let e = self.entity(side);
        let mut out: Vec<X> = e.key.iter().map(|k| at(e.span, &[k])).chain(self.counted(e)).collect();
        let mut paths = vec![];
        paths_of(only, &mut paths);
        out.extend(paths.into_iter().filter(|p| p.len() > 1 && p[0] == side).map(|p| X { e: E::Path(p[1..].to_vec()), span: only.span }));
        out
    }

    /// The values of other entities, and of siblings, that one value is made of.
    fn dependencies(&self, x: &X, e: &'a Entity, kept: &BTreeSet<String>, open: &mut Vec<(String, X)>) {
        match &x.e {
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.dependencies(&a.expr, e, kept, open),
                Some(Found::Link(l)) => {
                    let rest = X { e: E::Path(p[1..].to_vec()), span: x.span };
                    for k in self.keys(l, x.span).into_iter().chain(l.as_of.clone()) {
                        self.dependencies(&k, e, kept, open);
                        open.push((e.name.clone(), k));
                    }
                    // a text of SQL runs once, and says then which of its rows have changed
                    if kept.contains(&l.to) || self.leans_on_sql(&rest, self.entity(&l.to)) {
                        open.push((l.to.clone(), rest));
                    } else {
                        // not stored itself, but it may lean on something stored
                        self.dependencies(&rest, self.entity(&l.to), kept, open);
                    }
                }
                _ => (),
            },
            E::Call(c) if c.per.is_some() => {
                let (per, order) = c.per.as_ref().expect("just seen");
                for y in c.args.iter().chain(per).chain(order.iter().map(|o| &o.0)).chain(&c.filter) {
                    if !matches!(y.e, E::Num(_) | E::Text(_) | E::Bool(_) | E::Date(_) | E::Null) {
                        open.push((e.name.clone(), y.clone()));
                    }
                    self.dependencies(y, e, kept, open);
                }
            }
            E::Call(c) => {
                if let Some(child) = first_name(x).and_then(|n| self.p.entity(&n)).filter(|c| find(self.p, e, &c.name).is_none() && c.name != e.name) {
                    for y in c.args.iter().chain(&c.filter) {
                        let y = without(y, &child.name);
                        if !matches!(&y.e, E::Path(p) if p.is_empty()) {
                            open.push((child.name.clone(), y));
                        }
                    }
                    let l = child.links.iter().find(|l| l.to == e.name).expect("checked");
                    open.extend(self.keys(l, x.span).into_iter().chain(self.counted_in(child, &e.name)).map(|k| (child.name.clone(), k)));
                    return;
                }
                x.parts().into_iter().for_each(|p| self.dependencies(p, e, kept, open));
            }
            _ => x.parts().into_iter().for_each(|p| self.dependencies(p, e, kept, open)),
        }
    }

    /// Is it a row written in SQL, or does the value come from one?
    fn leans_on_sql(&self, x: &X, e: &'a Entity) -> bool {
        matches!(e.from, From::Sql { .. })
            || match &x.e {
                E::Path(p) if p.is_empty() => false,
                E::Path(p) => match way(self.p, e, p) {
                    Some(Found::Attr(a)) => self.leans_on_sql(&a.expr, e),
                    Some(Found::Link(l)) => self.leans_on_sql(&X { e: E::Path(p[1..].to_vec()), span: x.span }, self.entity(&l.to)) || self.keys(l, x.span).iter().chain(&l.as_of).any(|k| self.leans_on_sql(k, e)),
                    _ => false,
                },
                E::Call(_) if self.child_of(x, e).is_some() => false,
                _ => x.parts().into_iter().any(|p| self.leans_on_sql(p, e)),
            }
    }

    /// Objects of the engine that a value asks, itself or through its partners.
    fn objects_of(&self, x: &X, e: &'a Entity, out: &mut BTreeSet<String>) {
        if self.p.objects.is_empty() {
            return;
        }
        match &x.e {
            E::Path(p) if p.is_empty() => (),
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.objects_of(&a.expr, e, out),
                Some(Found::Link(l)) => {
                    self.keys(l, x.span).iter().chain(&l.as_of).for_each(|k| self.objects_of(k, e, out));
                    self.objects_of(&X { e: E::Path(p[1..].to_vec()), span: x.span }, self.entity(&l.to), out);
                }
                _ => (),
            },
            _ => {
                if let E::Call(c) = &x.e {
                    out.extend(c.objects.iter().cloned());
                }
                match self.child_of(x, e) {
                    Some(k) => x.parts().into_iter().for_each(|y| self.objects_of(&without(y, &k.name), k, out)),
                    None => x.parts().into_iter().for_each(|y| self.objects_of(y, e, out)),
                }
            }
        }
    }

    /// The same of a number over many rows, outside of what its rows say.
    fn objects_of_number(&self, x: &X, out: &mut BTreeSet<String>) {
        match &x.e {
            E::Path(p) if p.len() == 1 => {
                if let Some(m) = self.p.measure(&p[0]) {
                    self.objects_of_number(&m.expr, out);
                }
            }
            _ => {
                if let E::Call(c) = &x.e {
                    out.extend(c.objects.iter().cloned());
                    if c.gathers() {
                        return; // inside stand names of rows: `measure copies = sum(copies)`
                    }
                }
                x.parts().into_iter().for_each(|y| self.objects_of_number(y, out));
            }
        }
    }

    fn stored_with(&self, e: &str, x: &X) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            if n.entity == e && n.cols.iter().any(|c| canon(&c.x) == canon(x)) && best.is_none_or(|b| self.nodes[b].level > n.level) {
                best = Some(i);
            }
        }
        best
    }

    /// Put a stored relation after everything it reads. `open`: those that wait for this one.
    fn order(&self, i: usize, open: &mut Vec<usize>, made: &mut BTreeSet<usize>, steps: &mut Vec<Step>) -> Result<()> {
        if made.contains(&i) || open.contains(&i) {
            return Ok(());
        }
        open.push(i);
        let n = &self.nodes[i];
        let e = self.entity(&n.entity);
        let mut causes = vec![];
        let mut whole = None;
        let mut note = None;
        let mut direct = BTreeSet::new();
        let mut groups: Vec<Vec<X>> = vec![];
        let below = self.nodes.iter().enumerate().filter(|(_, m)| m.entity == n.entity && m.level < n.level).max_by_key(|(_, m)| m.level).map(|(j, _)| j);
        // what the values of this round use
        let mut links: BTreeMap<String, Vec<X>> = BTreeMap::new();
        let mut kids: BTreeMap<String, Vec<X>> = BTreeMap::new();
        for c in n.cols.iter().filter(|c| c.level == n.level) {
            self.uses(&c.x, e, n.level, &mut links, &mut kids, &mut groups);
        }
        let clocks: Vec<&Col> = n.cols.iter().filter(|c| c.level == n.level && self.reads_now(&c.x, e, n.level)).collect();
        if !clocks.is_empty() {
            match clocks.iter().map(|c| self.on_stored(n, &c.x, e, &clocks)).collect::<Option<Vec<String>>>() {
                Some(values) => causes.push(Cause::Clock { values }),
                None => whole = Some("reads the present time".to_string()),
            }
        }
        // two that need each other cannot both be made first: the one that is made now does not read the other
        let circle = |other: &str| Some(format!("it and `{other}` need each other"));
        if let Some(j) = below {
            self.order(j, open, made, steps)?;
            causes.push(Cause::Round { node: j, groups: groups.clone() });
        } else {
            let clock = rows_read_now(e);
            match &e.from {
                From::Source { name, .. } => {
                    direct.insert(name.clone());
                    if clock {
                        whole = Some("which rows there are depends on the present time".into());
                    } else if self.p.source(name).is_some_and(|s| s.arrives.is_some()) {
                        causes.push(Cause::Rows { source: name.clone() });
                    } else {
                        whole = Some(format!("`{name}` does not say which rows are new (`arrives by`)"));
                    }
                }
                From::Pair { a, b, only } => {
                    let mut sides = vec![];
                    for side in [a, b].into_iter().filter(|s| *s != "day") {
                        let need = self.side(only, side);
                        let j = self.node(side, &need.iter().collect::<Vec<_>>()).and_then(|n| self.nodes.iter().position(|m| m.table == n.table)).expect("kept for its pairs");
                        self.order(j, open, made, steps)?;
                        if !made.contains(&j) {
                            whole = circle(side);
                        }
                        sides.push(j);
                    }
                    if clock && self.span_of(e, &self.nodes[sides[0]]).is_none() {
                        whole = Some("which rows there are depends on the present time".into());
                    }
                    causes.push(Cause::Pairs { sides, clock });
                }
                From::Sql { own, follows, .. } => {
                    let (mut sources, mut nodes) = (BTreeSet::new(), BTreeSet::new());
                    for s in own.sources().into_iter().map(|s| self.p.source(s).expect("resolved")) {
                        direct.insert(s.name.clone());
                        let f = follows.iter().find(|f| f.input == s.name).map(by_name);
                        match f {
                            _ if s.arrives.is_none() => whole = Some(format!("`{}` does not say which rows are new (`arrives by`)", s.name)),
                            Some((by, names)) if !s.merges || in_key(crate::check::rows_of(self.p, &s.name).expect("the same"), &by) => causes.push(Cause::Follow { input: s.name.clone(), node: None, by, names }),
                            Some((by, _)) => {
                                note = Some(format!("`{}` cannot follow {}: that table throws old versions of a row away, and what they said of ({}) with them; follow the thing that is made of it", e.name, s.name, by.iter().map(canon).collect::<Vec<_>>().join(", ")));
                                sources.insert(s.name.clone());
                            }
                            None => _ = sources.insert(s.name.clone()),
                        }
                    }
                    for question in own.questions() {
                        for r in self.question(question, None)?.reads {
                            let f = follows.iter().find(|f| f.input == r.home).map(by_name);
                            let need: Vec<&X> = r.need.iter().chain(f.iter().flat_map(|f| &f.0)).collect();
                            let j = self.node(&r.home, &need).and_then(|n| self.nodes.iter().position(|m| m.table == n.table)).expect("kept for the text");
                            self.order(j, open, made, steps)?;
                            if !made.contains(&j) {
                                whole = circle(&r.home);
                            }
                            match f {
                                Some((by, names)) => {
                                    if !causes.iter().any(|c| matches!(c, Cause::Follow { node: Some(k), .. } if *k == j)) {
                                        causes.push(Cause::Follow { input: r.home.clone(), node: Some(j), by, names });
                                    }
                                }
                                None => _ = nodes.insert(j),
                            }
                        }
                    }
                    if let Some(n) = own.unknown.first() {
                        whole = Some(format!("its text reads `{n}`, which is described nowhere"));
                    } else if let Some(f) = own.moody() {
                        whole = Some(format!("its text calls `{f}`, which can say something else every time"));
                    }
                    // what stands behind an object of the engine is behind its reader too
                    match self.p.behind_objects(&own.objects) {
                        None => whole = Some(format!("its text uses {}, and nobody said what that follows", own.objects.iter().map(|o| format!("`{o}`")).collect::<Vec<_>>().join(", "))),
                        Some(behind) => {
                            for s in behind.iter().filter_map(|s| self.p.source(s)) {
                                if s.arrives.is_none() {
                                    whole = Some(format!("`{}` does not say which rows are new (`arrives by`)", s.name));
                                }
                                sources.insert(s.name.clone());
                            }
                        }
                    }
                    causes.push(Cause::Text { sources, nodes, clock: own.reads_now() });
                }
            }
        }
        if n.cols.iter().any(|c| c.level == n.level && self.info(&c.x, e).is_ok_and(|i| i.moody)) {
            whole = Some("asks the engine for something that changes by itself".into());
        }
        let mut objects = BTreeSet::new();
        n.cols.iter().filter(|c| c.level == n.level).for_each(|c| self.objects_of(&c.x, e, &mut objects));
        if !objects.is_empty() {
            match self.p.behind_objects(&objects.iter().cloned().collect::<Vec<_>>()) {
                Some(s) if s.iter().all(|s| self.p.source(s).is_some_and(|s| s.arrives.is_some())) => causes.push(Cause::Text { sources: s, nodes: BTreeSet::new(), clock: false }),
                _ => whole = Some(format!("asks {}, and nobody can say when that changes", objects.iter().map(|o| format!("`{o}`")).collect::<Vec<_>>().join(", "))),
            }
        }
        for (name, used) in links {
            let l = e.link(&name).expect("collected from a link");
            let keys = self.keys(l, e.span);
            // values that are kept, by where; and those that are not
            let mut kept: BTreeMap<usize, Vec<X>> = BTreeMap::new();
            let mut loose: Vec<X> = vec![];
            for x in used {
                match self.stored_with(&l.to, &x) {
                    Some(j) => {
                        self.order(j, open, made, steps)?;
                        (if made.contains(&j) { kept.entry(j).or_default() } else { &mut loose }).push(x);
                    }
                    None => loose.push(x),
                }
            }
            let mut from = vec![];
            if !loose.is_empty() || kept.is_empty() {
                let mut sources = BTreeSet::new();
                if self.arrived(self.entity(&l.to), &loose, &mut sources).is_some() {
                    direct.extend(sources.iter().cloned());
                    from.push(Changed::Arrived { entity: l.to.clone(), values: loose, from: sources });
                } else {
                    whole = Some(format!("nobody says which `{}` changed", l.to));
                }
            }
            from.extend(kept.into_iter().map(|(j, used)| Changed::Stored(j, used)));
            causes.extend(from.into_iter().map(|from| Cause::Partner { link: name.clone(), keys: keys.clone(), as_of: l.as_of.clone(), from }));
        }
        for (child, xs) in kids {
            let c = self.entity(&child);
            let l = c.links.iter().find(|l| l.to == e.name).expect("checked");
            let keys = self.keys(l, e.span);
            let mut nodes = BTreeSet::new();
            for x in xs.iter().chain(&keys) {
                let need: Vec<&X> = std::iter::once(x).chain(&keys).filter(|x| !matches!(&x.e, E::Path(p) if p.is_empty())).collect();
                nodes.extend(self.node(&child, &need).and_then(|n| self.nodes.iter().position(|m| m.table == n.table)));
            }
            for j in nodes {
                self.order(j, open, made, steps)?;
                if !made.contains(&j) {
                    whole = circle(&child);
                }
                causes.push(Cause::Child { node: j, keys: keys.clone() });
            }
        }
        let rows = self.rows_meaning(e);
        let cols = n.cols.iter().map(|c| (c.name.clone(), fingerprint(&format!("{rows}|{}", self.meaning(&c.x, e))))).collect();
        open.pop();
        made.insert(i);
        steps.push(Step { node: i, key: e.key.clone(), cols, causes, whole, groups, direct, note });
        Ok(())
    }

    /// Links, children and sibling groups that a value of round `level` touches directly.
    fn uses(&self, x: &X, e: &'a Entity, level: usize, links: &mut BTreeMap<String, Vec<X>>, kids: &mut BTreeMap<String, Vec<X>>, groups: &mut Vec<Vec<X>>) {
        // a value that the round before has stored is read from there; every other one follows its links itself
        let there = |x: &X| self.nodes.iter().filter(|m| m.entity == e.name && m.level < level).max_by_key(|m| m.level).is_some_and(|m| m.cols.iter().any(|c| canon(&c.x) == canon(x)));
        if self.info(x, e).is_ok_and(|i| i.level < level) && there(x) {
            return;
        }
        match &x.e {
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.uses(&a.expr, e, level, links, kids, groups),
                Some(Found::Link(l)) => {
                    let rest = X { e: E::Path(p[1..].to_vec()), span: x.span };
                    let used = links.entry(l.name.clone()).or_default();
                    if !used.iter().any(|x| canon(x) == canon(&rest)) {
                        used.push(rest);
                    }
                    for k in self.keys(l, x.span).into_iter().chain(l.as_of.clone()) {
                        self.uses(&k, e, level, links, kids, groups);
                    }
                }
                _ => (),
            },
            E::Call(c) if c.per.is_some() => {
                let per = c.per.as_ref().expect("just seen").0.clone();
                let name = |v: &[X]| v.iter().map(canon).collect::<Vec<_>>();
                if !groups.iter().any(|g| name(g) == name(&per)) {
                    groups.push(per);
                }
            }
            E::Call(c) => {
                if let Some(child) = first_name(x).and_then(|n| self.p.entity(&n)).filter(|c| find(self.p, e, &c.name).is_none() && c.name != e.name) {
                    kids.entry(child.name.clone()).or_default().extend(c.args.iter().chain(&c.filter).map(|y| without(y, &child.name)).chain(self.counted_in(child, &e.name)));
                    return;
                }
                x.parts().into_iter().for_each(|p| self.uses(p, e, level, links, kids, groups));
            }
            _ => x.parts().into_iter().for_each(|p| self.uses(p, e, level, links, kids, groups)),
        }
    }

    /// What a value needs besides the present time. With these stored, a later time can be tried on the stored row.
    fn without_now(&self, x: &X, e: &'a Entity, out: &mut Vec<X>) {
        if matches!(x.e, E::Num(_) | E::Text(_) | E::Bool(_) | E::Date(_) | E::Null) {
            return;
        }
        if self.info(x, e).is_ok_and(|i| !i.clock) {
            return out.push(x.clone());
        }
        match &x.e {
            E::Path(p) => {
                if let Some(Found::Attr(a)) = way(self.p, e, p) {
                    self.without_now(&a.expr, e, out);
                }
            }
            E::Call(c) if c.per.is_some() || self.child_of(x, e).is_some() => (),
            _ => x.parts().into_iter().for_each(|p| self.without_now(p, e, out)),
        }
    }

    fn child_of(&self, x: &X, e: &Entity) -> Option<&'a Entity> {
        first_name(x).and_then(|n| self.p.entity(&n)).filter(|c| find(self.p, e, &c.name).is_none() && c.name != e.name)
    }

    /// Does the value read the present time itself, and not through something stored that says when it changed?
    fn reads_now(&self, x: &X, e: &'a Entity, level: usize) -> bool {
        let Ok(info) = self.info(x, e) else { return false };
        let below = |x: &X| self.nodes.iter().any(|m| m.entity == e.name && m.level < level && m.cols.iter().any(|c| canon(&c.x) == canon(x)));
        if !info.clock || (info.level < level && below(x)) {
            return false;
        }
        match &x.e {
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.reads_now(&a.expr, e, level),
                Some(Found::Link(l)) => {
                    let rest = X { e: E::Path(p[1..].to_vec()), span: x.span };
                    self.stored_with(&l.to, &rest).is_none() || self.keys(l, x.span).iter().chain(&l.as_of).any(|k| self.reads_now(k, e, level))
                }
                Some(Found::Column(_)) => false,
                None => p.len() == 1 || self.reads_now(&X { e: E::Path(p[1..].to_vec()), span: x.span }, e, level),
            },
            E::Call(c) if c.per.is_some() => {
                let (per, order) = c.per.as_ref().expect("just seen");
                c.args.iter().chain(per).chain(order.iter().map(|o| &o.0)).chain(&c.filter).any(|y| self.reads_now(y, e, level))
            }
            E::Call(c) => match self.child_of(x, e) {
                Some(child) => c.args.iter().chain(&c.filter).map(|y| without(y, &child.name)).any(|y| self.info(&y, child).is_ok_and(|i| i.clock) && self.stored_with(&child.name, &y).is_none()),
                None => x.parts().into_iter().any(|p| self.reads_now(p, e, level)),
            },
            _ => x.parts().into_iter().any(|p| self.reads_now(p, e, level)),
        }
    }

    /// The value written over the stored row, if everything but the time is there.
    fn on_stored(&self, n: &Node, x: &X, e: &'a Entity, clocks: &[&Col]) -> Option<String> {
        let have = n.cols.iter().filter(|c| !clocks.iter().any(|k| k.name == c.name)).map(|c| (canon(&c.x), c.name.clone())).collect();
        self.value_over(x, e, have)
    }

    /// Does a number read the present time outside of its sums?
    fn number_reads_now(&self, x: &X) -> bool {
        match &x.e {
            E::Path(p) if p == &["now"] => true,
            E::Path(p) if p.len() == 1 => self.p.measure(&p[0]).is_some_and(|m| self.number_reads_now(&m.expr)),
            E::Call(c) if c.moody() => true,
            E::Call(c) if c.gathers() => false,
            _ => x.parts().into_iter().any(|p| self.number_reads_now(p)),
        }
    }

    /// Keys of an entity for which something arrived that can change these values, as a SELECT over the sources. Nothing if they do not say,
    /// or if a row can change without anything arriving for it.
    pub fn arrived(&self, e: &'a Entity, values: &[X], from: &mut BTreeSet<String>) -> Option<String> {
        let From::Source { name, .. } = &e.from else { return None };
        if rows_read_now(e) || self.p.source(name)?.arrives.is_none() {
            return None;
        }
        from.insert(name.clone());
        let key = e.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ");
        let mut parts = vec![format!("SELECT {} FROM {name} WHERE {}", self.key_columns(e), self.news.get(name).map_or("true".into(), |n| n.fresh.clone()))];
        let mut links = BTreeMap::new();
        for x in values {
            self.through(x, e, &mut links)?;
        }
        for (name, rest) in links {
            // a partner of the partner: every row of e that points to a changed one
            let l = e.link(&name).expect("collected from a link");
            let inner = self.arrived(self.entity(&l.to), &rest, from)?;
            let on: Vec<(String, X)> = self.keys(l, e.span).into_iter().enumerate().map(|(i, k)| (format!("on{i}__"), k)).collect();
            let names: Vec<&str> = on.iter().map(|o| o.0.as_str()).collect();
            let mut need: Vec<(String, X)> = e.key.iter().map(|k| (k.clone(), at(e.span, &[k]))).collect();
            need.extend(on.iter().cloned());
            let when = match &l.as_of {
                None => format!("{} IN ({inner})", tuple(&names)),
                Some(t) => {
                    need.push(("t__".into(), t.clone()));
                    since(&names, "t__", &inner)
                }
            };
            parts.push(format!("SELECT {key} FROM ({}) AS r WHERE {when}", self.bare().rows(e, &need, None).ok()?));
        }
        Some(parts.join("\n  UNION ALL "))
    }

    /// The links that a value follows, with what it asks of each partner. Nothing if it also looks at siblings, parts or the present time.
    fn through(&self, x: &X, e: &'a Entity, out: &mut BTreeMap<String, Vec<X>>) -> Option<()> {
        match &x.e {
            E::Path(p) if p.is_empty() => Some(()),
            E::Path(p) if p.len() > 1 && p[0] == e.name && e.link(&p[0]).is_none() => self.through(&X { e: E::Path(p[1..].to_vec()), span: x.span }, e, out),
            E::Path(p) => match way(self.p, e, p)? {
                Found::Attr(a) => self.through(&a.expr, e, out),
                Found::Column(_) => Some(()),
                Found::Link(l) => {
                    for k in self.keys(l, x.span).iter().chain(&l.as_of) {
                        self.through(k, e, out)?;
                    }
                    out.entry(l.name.clone()).or_default().push(X { e: E::Path(p[1..].to_vec()), span: x.span });
                    Some(())
                }
            },
            E::Call(c) if c.per.is_some() || c.moody() || self.child_of(x, e).is_some() => None,
            _ => x.parts().into_iter().try_for_each(|y| self.through(y, e, out)),
        }
    }

    /// Of a thing and its days, written over what is stored of the thing: does it count, its first and its last day, and
    /// its values that decide about single days.
    fn span_of(&self, e: &'a Entity, side: &Node) -> Option<(String, String, String, Vec<String>)> {
        let From::Pair { a, b, only } = &e.from else { return None };
        if b != "day" {
            return None;
        }
        let s = self.entity(a);
        let over = |x: &X| {
            let inside = map_paths(x, &|p| if p.len() > 1 && p[0] == e.name { p[1..].to_vec() } else { p.to_vec() });
            self.value_over(&without(&inside, a), s, side.cols.iter().map(|c| (canon(&c.x), c.name.clone())).collect())
        };
        let (from, to) = days_between(only)?;
        let mut counts = vec![];
        let mut single = vec![];
        for c in conjuncts(only) {
            if !speaks_of_day(c, e) {
                counts.push(over(c)?);
            } else if !matches!(&c.e, E::Between(d, ..) if matches!(&d.e, E::Path(p) if p == &["day"])) {
                let mut paths = vec![];
                paths_of(c, &mut paths);
                for p in paths.iter().map(|p| if p.len() > 1 && p[0] == e.name { &p[1..] } else { &p[..] }).filter(|p| p.len() > 1 && p[0] == *a) {
                    single.push(over(&X { e: E::Path(p.to_vec()), span: c.span })?);
                }
            }
        }
        if let Some(c) = self.counted(s) {
            counts.push(over(&c)?);
        }
        Some((if counts.is_empty() { "true".into() } else { counts.join(" AND ") }, over(from)?, over(to)?, single))
    }

    /// Whose clock says what time it is.
    fn now_meaning(&self) -> String {
        self.p.clock.as_ref().map_or("now".into(), |(t, c)| format!("now of {t}.{c}"))
    }

    /// The whole definition behind a value, names of steps left out: equal text, equal meaning.
    pub fn meaning(&self, x: &X, e: &'a Entity) -> String {
        match &x.e {
            E::Path(p) if p.is_empty() => "row".into(),
            E::Path(p) if p.len() > 1 && p[0] == e.name && e.link(&p[0]).is_none() => self.meaning(&X { e: E::Path(p[1..].to_vec()), span: x.span }, e),
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.meaning(&a.expr, e),
                Some(Found::Link(l)) => {
                    let to = self.entity(&l.to);
                    let on: Vec<String> = self.keys(l, x.span).iter().chain(&l.as_of).map(|k| self.meaning(k, e)).collect();
                    format!("[{} {} {} {:?}].{}", self.rows_meaning(to), match (&l.as_of, l.oldest.flatten()) { (Some(_), Some(n)) => format!("as of up to {n}"), (Some(_), None) => "as of".into(), _ => "at".to_string() }, on.join(","), l.absent, self.meaning(&X { e: E::Path(p[1..].to_vec()), span: x.span }, to))
                }
                // what it promises about a missing value decides what a count of it counts
                Some(Found::Column(c)) => format!("{}:{}{}{}", c.name, c.ty, if c.blank { " or ''" } else { "" }, match &c.means { Some(Means::Value(x)) => format!(" means {}", crate::show::show(x)), Some(Means::Unknown) => " means unknown".into(), _ => String::new() }),
                None if p == &["now"] => self.now_meaning(),
                None => p.join("."),
            },
            E::Call(c) => {
                let child = first_name(x).and_then(|n| self.p.entity(&n)).filter(|c| find(self.p, e, &c.name).is_none() && c.name != e.name);
                let (at, strip) = match child {
                    Some(k) if c.per.is_none() => (k, true),
                    _ => (e, false),
                };
                let go = |y: &X| if strip { self.meaning(&without(y, &at.name), at) } else { self.meaning(y, at) };
                let zone = if matches!(c.name.as_str(), "day" | "week" | "month" | "quarter" | "year" | "hour" | "weekday") { self.p.zone.clone().unwrap_or_default() } else { String::new() };
                let mut s = format!("{}{zone}{}", crate::show::head(c, &c.args.iter().map(go).collect::<Vec<_>>()), self.objects_meaning(&c.objects));
                if strip {
                    s += &format!(" of {} counting {}", self.rows_meaning(at), self.counted_in(at, &e.name).map(|c| self.meaning(&c, at)).unwrap_or_default());
                }
                if let Some(f) = &c.filter {
                    s += &format!(" where {}", go(f));
                }
                if let Some((t, per)) = &c.at_last {
                    s += &format!(" last {} per {}", go(t), per.iter().map(go).collect::<Vec<_>>().join(","));
                }
                if let Some((per, by)) = &c.per {
                    s += &format!(" per {} by {} among {}", per.iter().map(go).collect::<Vec<_>>().join(","), by.iter().map(|(x, d)| format!("{}{d}", go(x))).collect::<Vec<_>>().join(","), self.counted_meaning(e));
                }
                s
            }
            E::Bin(op @ ("and" | "or" | "+" | "*" | "="), a, b) => {
                let mut v = [self.meaning(a, e), self.meaning(b, e)];
                v.sort();
                format!("({})", v.join(op))
            }
            E::Bin(op, a, b) => format!("({}{op}{})", self.meaning(a, e), self.meaning(b, e)),
            E::Until(a, d, b, t) => format!("({} until {d} of {} then {})", self.meaning(a, e), self.meaning(t, e), self.meaning(b, e)),
            _ => crate::show::written(x, &|p| self.meaning(p, e)),
        }
    }

    pub fn rows_meaning(&self, e: &'a Entity) -> String {
        let from = match &e.from {
            From::Source { name, latest, only } => format!("{name} latest {latest:?} where {}", only.as_ref().map(|o| self.meaning(o, e)).unwrap_or_default()),
            From::Pair { a, b, only } => {
                let side = |s: &str| if s == "day" { "day".to_string() } else { self.counted_meaning(self.entity(s)) };
                format!("pairs of {} and {} where {}", side(a), side(b), self.meaning(only, e))
            }
            From::Sql { own, follows, .. } => {
                let promises: Vec<String> = follows.iter().map(|f| format!("{} by {}", f.input, by_name(f).0.iter().chain(&f.by.iter().map(|b| b.expr.clone()).collect::<Vec<_>>()).map(canon).collect::<Vec<_>>().join(","))).collect();
                format!("sql {} follows {}", self.own_meaning(own), promises.join(";"))
            }
        };
        // a setting or a function of one's own can change what everything says
        let session: Vec<String> = self.p.sessions.iter().map(Own::text).collect();
        format!("{{{from} key {}{}}}", e.key.join(","), session.join(";"))
    }

    /// A text with the meaning of everything that stands in its holes.
    pub fn own_meaning(&self, own: &'a Own) -> String {
        if let Some(m) = self.said.borrow().get(&(own as *const Own)) {
            return m.clone();
        }
        let part = |p: &'a Piece| match p {
            Piece::Rows(question) => self.asked_meaning(question).unwrap_or_default(),
            Piece::Text(t) => t.clone(),
            Piece::Source(t) => t.written.clone(),
            Piece::Column { written, .. } => written.clone(),
            Piece::Name(n, _) => n.clone(),
            Piece::Now => self.now_meaning(),
        };
        let objects = self.objects_meaning(&own.objects);
        let m = fingerprint(&format!("{} {}{objects}", own.engine, own.pieces.iter().map(part).collect::<Vec<_>>().join("\u{1}")));
        self.said.borrow_mut().insert(own, m.clone());
        m
    }

    pub fn objects_meaning(&self, names: &[String]) -> String {
        names.iter().filter_map(|o| self.p.object(o)).map(|o| self.object_meaning(o)).collect()
    }

    /// Its text, and those of the objects that it reads.
    pub fn object_meaning(&self, o: &'a Object) -> String {
        fingerprint(&format!("{}{}", o.own.text(), o.reads.iter().filter_map(|r| self.p.object(r)).map(|r| self.object_meaning(r)).collect::<String>()))
    }

    /// Objects that only the engine knows: the statements that make them, or that tell them of a change. Before a run come those
    /// that read sources alone; after it the others, `due` says which of them.
    pub fn objects(&self, m: &Memory, due: Option<&BTreeSet<String>>) -> Vec<(&'a str, &'static str, String)> {
        let mut out: Vec<(&'a str, &'static str, String)> = vec![];
        for o in self.p.objects.iter().filter(|o| o.late == due.is_some() && (o.own.engine == "sql" || o.own.engine == self.d.about().word)) {
            let print = vec![(OBJECT.to_string(), self.object_meaning(o))];
            let text = |t: &Own| format!("{};\n", t.text().trim().trim_end_matches(';'));
            let news = || due.map_or_else(|| o.reads.iter().any(|r| self.news.get(r).is_some_and(|n| !n.quiet)), |d| d.contains(&o.name)) || o.reads.iter().any(|r| out.iter().any(|x| x.0 == r));
            let (word, script) = match &o.then {
                _ if m.made.get(&o.name) != Some(&print) => ("made", if m.made.contains_key(&o.name) { self.gone(o) } else { String::new() } + &text(&o.own)),
                Some(then) if m.distrust || news() => ("brought up to date", text(then)),
                _ => continue,
            };
            out.push((&o.name, word, script + &self.d.note(&o.name, &pairs(&print), m.version + 1)));
        }
        out
    }

    /// `IF NOT EXISTS` would keep an object that says something else than its new text. A statement that fails while it is there.
    pub fn gone(&self, o: &Object) -> String {
        if !o.stays() {
            return String::new();
        }
        let words = format!("{} is there already, and its text is another one now: IF NOT EXISTS would keep the old one. Drop it first, or give the new one a new name", o.name);
        self.d.stop_if_there(&crate::native::without_quotes(&o.name), &words)
    }

    /// What a guard insists on, and of which rows.
    pub fn guard_meaning(&self, g: &crate::world::Guard<'a>) -> String {
        format!("{} of {}", self.meaning(g.x, g.e), self.rows_meaning(g.e))
    }

    /// Rows, and which of them count.
    fn counted_meaning(&self, e: &'a Entity) -> String {
        format!("{} counting {}", self.rows_meaning(e), self.counted(e).map(|c| self.meaning(&c, e)).unwrap_or_default())
    }

    pub fn number_meaning(&self, x: &X, home: Option<&'a Entity>) -> String {
        match &x.e {
            E::Path(p) if p.len() == 1 && self.p.measure(&p[0]).is_some() => {
                let m = self.p.measure(&p[0]).expect("just seen");
                self.number_meaning(&m.expr, self.p.entity(&m.entity).or(home))
            }
            E::Call(c) if c.gathers() => match home {
                Some(h) => format!("{} of {}", self.meaning(x, h), self.counted_meaning(h)),
                None => canon(x),
            },
            E::Bin(op, a, b) => format!("({}{op}{})", self.number_meaning(a, home), self.number_meaning(b, home)),
            E::Call(c) => format!("{}{}{}", crate::show::head(c, &c.args.iter().map(|a| self.number_meaning(a, home)).collect::<Vec<_>>()), self.objects_meaning(&c.objects), c.per.as_ref().map(|p| format!(" per {}", p.0.iter().map(canon).collect::<Vec<_>>().join(","))).unwrap_or_default()),
            E::Path(p) if p == &["now"] => self.now_meaning(),
            // a condition speaks of numbers too
            _ => crate::show::written(x, &|p| self.number_meaning(p, home)),
        }
    }
}

/// What a text follows something by, and how that is called here; in the order of these names.
fn by_name(f: &Follow) -> (Vec<X>, Vec<String>) {
    let mut v: Vec<(String, X)> = f.by.iter().enumerate().map(|(n, b)| (b.name.clone().unwrap_or_else(|| crate::sql::said(&b.expr, n)), b.expr.clone())).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|(n, x)| (x, n)).unzip()
}

impl Followed {
    pub fn limits(&self, e: &Entity, table: &str) -> BTreeMap<(String, String), (Vec<X>, String)> {
        self.inputs.iter().map(|(input, by)| ((e.name.clone(), input.clone()), (by.clone(), table.to_string()))).collect()
    }
}

/// Does it depend on the present time which rows there are?
fn rows_read_now(e: &Entity) -> bool {
    let only = match &e.from {
        From::Source { only, .. } => only.as_ref(),
        From::Pair { only, .. } => Some(only),
        From::Sql { .. } => None,
    };
    let mut paths = vec![];
    only.into_iter().for_each(|x| paths_of(x, &mut paths));
    paths.iter().any(|p| p == &["now"]) || only.is_some_and(X::moody)
}

pub fn tuple<T: AsRef<str>>(v: &[T]) -> String {
    let all = v.iter().map(AsRef::as_ref).collect::<Vec<&str>>().join(", ");
    if v.len() == 1 { all } else { format!("({all})") }
}

/// Rows whose newest partner not later than `t` may be another one: a new partner is asked by every row from its day on.
fn since<T: AsRef<str>>(on: &[T], t: &str, changed: &str) -> String {
    let names: Vec<String> = (0..=on.len()).map(|i| format!("p{i}__")).collect();
    let all = names.join(", ");
    format!("{} IN (SELECT {} FROM ({changed}) AS c({all})) AND {t} >= (SELECT min({}) FROM ({changed}) AS c({all}))", tuple(on), names[..on.len()].join(", "), names[on.len()])
}

/// What the house remembers between two refreshes.
#[derive(Default, Debug)]
pub struct Memory {
    pub seen: BTreeMap<String, End>,
    /// the last run did not finish, or somebody asks for it: build everything again
    pub distrust: bool,
    /// the present time of the last run
    pub now: Option<String>,
    /// table -> its columns with the fingerprints of what they meant
    pub made: BTreeMap<String, Vec<(String, String)>>,
    pub version: u64,
    /// where runs were stopped since the last one that finished: source, its newest arrival then
    pub stopped: Vec<(String, String)>,
    /// source -> the arrival after which its numbers are of another size, and somebody said that this is right
    pub units: BTreeMap<String, String>,
    /// objects of the engine that the last run did not come to
    pub due: Vec<String>,
    noted: u64,
}

impl Memory {
    /// The columns of a stored table, and how it was stored.
    pub fn had(&self, table: &str) -> (Option<Vec<(String, String)>>, Option<String>) {
        let all = self.made.get(table);
        let how = all.and_then(|c| c.iter().find(|c| c.0 == STORED)).map(|c| c.1.clone());
        (all.map(|c| c.iter().filter(|c| c.0 != STORED).cloned().collect()), how)
    }

    /// The names of the tables that it knows, as texts.
    pub fn tables(&self) -> String {
        let real = self.made.iter().filter(|(n, c)| !n.starts_with('(') && !c.iter().any(|c| c.0 == VIEW || c.0 == OBJECT));
        real.map(|(n, _)| format!("'{}'", crate::native::without_quotes(n))).collect::<Vec<_>>().join(", ")
    }

    /// The last run broke off, perhaps between two statements about one table: what is known of a table holds as far as it is there.
    pub fn only(&mut self, there: &[Value]) {
        self.made.retain(|name, cols| {
            if name.starts_with('(') || cols.iter().any(|c| c.0 == VIEW || c.0 == OBJECT) {
                return true;
            }
            let name = crate::native::without_quotes(name);
            cols.retain(|c| c.0 == STORED || there.iter().any(|r| r["source"] == name.as_str() && r["col"] == c.0.as_str()));
            cols.iter().any(|c| c.0 != STORED)
        });
    }

    pub fn read(rows: &[Value]) -> Memory {
        let mut m = Memory::default();
        for r in rows {
            let text = |k: &str| r[k].as_str().unwrap_or_default().to_string();
            let count = |k: &str| r[k].as_u64().unwrap_or(0);
            let pairs = || text("cols").split(',').filter_map(|c| c.split_once('=')).map(|(n, p)| (n.replace("%2C", ",").replace("%3D", "=").replace("%25", "%"), p.to_string())).collect::<Vec<_>>();
            match (text("what").as_str(), text("name").as_str()) {
                ("seen", source) if !text("value").is_empty() || text("cols").is_empty() => _ = m.seen.insert(source.to_string(), End { by: text("cols"), upto: text("value"), before: count("version"), at: count("last"), since: text("since"), print: text("print") }),
                ("seen", _) => (),
                (_, "(run)") => m.distrust = text("cols") == "started",
                (_, "(now)") => m.now = Some(text("cols")),
                (_, "(due)") => m.due = text("cols").split(',').filter(|d| !d.is_empty()).map(str::to_string).collect(),
                (_, name @ ("(stopped)" | "(units)")) => {
                    m.noted = m.noted.max(count("version"));
                    if name == "(units)" { m.units = pairs().into_iter().collect() } else { m.stopped = pairs() }
                }
                (_, name) => {
                    m.version = m.version.max(count("version"));
                    if !text("cols").is_empty() {
                        m.made.insert(name.to_string(), pairs());
                    }
                }
            }
        }
        m
    }
}

/// Read the memory; `new`: make it if there is none.
pub fn remember(d: Db, new: bool) -> String {
    let make = if new { d.make_memory() } else { String::new() };
    let (seen, made) = (d.stored(&format!("{HOUSE}.seen")), d.stored(&format!("{HOUSE}.made")));
    format!("{make}SELECT 'seen' AS what, source AS name, upto AS value, arrives AS cols, row_count AS version, last_count AS last, since, print FROM {seen} UNION ALL SELECT 'made', name, '', cols, version, 0, '', '' FROM {made};\n")
}

/// A planted fault, to test the tests.
pub fn planted(word: &str) -> bool {
    std::env::var("PLANT").is_ok_and(|p| p.split(',').any(|p| p == word))
}

impl<'a> Gen<'a> {
    /// The script that brings every stored table up to date, for what the house remembers; and what else there is to say.
    /// The objects that must be told of it afterwards come last.
    pub fn script(&self, plan: &Plan<'a>, m: &Memory, ends: &BTreeMap<String, End>, accept: bool) -> Result<(String, Vec<String>, BTreeSet<String>)> {
        let v = m.version + 1;
        let quiet = |s: &String| self.news.get(s).is_some_and(|n| n.quiet);
        let note = |name: &str, text: String, version: u64| Act::Note { name: name.to_string(), text, version };
        let mut acts: Vec<Act> = vec![];
        // made in this run already: only these can be read
        let mut made: Vec<usize> = vec![];
        // and those that may have changed
        let mut busy: BTreeSet<usize> = BTreeSet::new();
        let mut still = 0;
        let mut said = vec![];
        for st in &plan.steps {
            let n = &self.nodes[st.node];
            let e = self.entity(&n.entity);
            let t = self.short(st.node);
            let (had, how) = m.had(&n.table);
            let (known, moved) = if n.stored.is_some() || how.is_some() { (had, None) } else { self.renamed(&n.table, had.as_ref(), &st.cols, &st.key) };
            let only_moved = moved.is_some();
            acts.extend(self.moved(&n.table, &st.cols, moved));
            let lies = how == n.stored.as_ref().map(|k| k.print.clone());
            let same = lies && known.as_ref().is_some_and(|k| st.cols.iter().all(|c| k.contains(c)));
            said.extend(st.note.iter().map(|n| format!("note: {n}")));
            let mut why = if known.is_none() {
                Some("first time".to_string())
            } else if !lies {
                Some("it is stored in another way now".into())
            } else if !same {
                Some("its definition changed".into())
            } else if m.distrust {
                Some("everything is built again".into())
            } else if st.direct.iter().any(|s| self.news.get(s).is_some_and(|n| n.behind)) {
                Some("old rows of a source changed".into())
            } else if m.now.is_none() && st.causes.iter().any(|c| matches!(c, Cause::Clock { .. } | Cause::Pairs { clock: true, .. })) {
                Some("nobody knows the last present time".into())
            } else {
                st.whole.clone()
            };
            let later = m.now.as_ref() != Some(&self.p.now);
            let causes: Vec<&Cause> = st
                .causes
                .iter()
                .filter(|c| match c {
                    Cause::Rows { source } => !quiet(source) && !planted("rows"),
                    Cause::Round { node, .. } => busy.contains(node) && !planted("round"),
                    Cause::Child { node, .. } => busy.contains(node) && !planted("child"),
                    Cause::Partner { from: Changed::Stored(j, _), .. } => busy.contains(j) && !planted("partner"),
                    Cause::Partner { from: Changed::Arrived { from, .. }, .. } => !from.iter().all(quiet) && !planted("partner"),
                    Cause::Pairs { sides, clock } => (*clock && later || sides.iter().any(|j| busy.contains(j))) && !planted("pairs"),
                    Cause::Clock { .. } => later && !planted("clock"),
                    Cause::Text { sources, nodes, clock } => (*clock && later || !sources.iter().all(quiet) || nodes.iter().any(|j| busy.contains(j))) && !planted("text"),
                    Cause::Follow { input, node, .. } => node.map_or_else(|| !quiet(input), |j| busy.contains(&j)) && !planted("follows"),
                })
                .collect();
            if causes.iter().any(|c| matches!(c, Cause::Text { .. })) {
                why = why.or(Some("something that its text reads has changed".into()));
            }
            made.push(st.node);
            if why.is_none() && causes.is_empty() {
                if only_moved {
                    acts.push(note(&n.table, made_of(&st.cols, &n.stored), v));
                }
                still += 1;
                continue;
            }
            busy.insert(st.node);
            let mut s = format!("-- {} round {}{}\n", n.entity, n.level, why.as_ref().map(|w| format!(": whole ({w})")).unwrap_or_default());
            let key: Vec<String> = st.key.iter().map(|k| q(&self.column(n, &at(e.span, &[k])))).collect();
            let nulls = st.key.iter().any(|k| self.nullable(&at(e.span, &[k]), e));
            let need: Vec<(String, X)> = n.cols.iter().map(|c| (c.name.clone(), c.x.clone())).collect();
            let below = self.nodes.iter().enumerate().filter(|(_, b)| b.entity == n.entity && b.level < n.level).max_by_key(|(_, b)| b.level);
            // compute the node itself, not a read of its stored copy
            let compute = |only: Option<&Only>, extra: Option<String>| -> Result<String> { self.from_made(&made[..made.len() - 1]).computed(e, &need, only, below.map(|b| b.1), extra) };
            let mut limit = Some(self.d.among(&key, &format!("{t}_keys"), nulls));
            if why.is_some() {
                s += &self.temp(&format!("{t}_new"), &compute(None, None)?);
                limit = None;
            } else if let (Some((j, b)), [g], [Cause::Round { .. }]) = (below, &st.groups[..], &causes[..])
                && !g.is_empty()
            {
                // only siblings changed: whole groups, found by the changed rows alone
                let col = |n: &Node, x: &X| q(&self.column(n, x));
                let nulls = g.iter().any(|x| self.nullable(x, e));
                let groups = format!("{t}_groups");
                s += &self.temp(&groups, &format!("SELECT DISTINCT {} FROM {}_diff", g.iter().map(|x| col(b, x)).collect::<Vec<_>>().join(", "), self.short(j)));
                s += &self.temp(&format!("{t}_new"), &compute(None, Some(self.d.among(&g.iter().map(|x| format!("t.{}", col(b, x))).collect::<Vec<_>>(), &groups, nulls)))?);
                limit = Some(self.d.among(&g.iter().map(|x| col(n, x)).collect::<Vec<_>>(), &groups, nulls));
            } else if causes.iter().all(|c| matches!(c, Cause::Follow { .. })) {
                // the text is asked about these values only, once for each way to follow; what an earlier one has answered is left out
                let mut arms = vec![];
                let mut some = vec![];
                let all = self.followed(st, &causes)?;
                let tables: Vec<String> = (0..all.len()).map(|i| format!("{t}_follow{i}")).collect();
                let inside = |f: &Followed, table: &str, col: &dyn Fn(&str) -> String| self.d.among(&f.names.iter().map(|n| col(n)).collect::<Vec<_>>(), table, f.names.iter().any(|n| self.nullable(&at(e.span, &[n]), e)));
                for (i, f) in all.iter().enumerate() {
                    s += &self.temp(&tables[i], &f.values);
                    let mut g = self.from_made(&made[..made.len() - 1]);
                    g.limits = f.limits(e, &tables[i]);
                    let mut also = vec![inside(f, &tables[i], &|n| format!("t.{}", q(n)))];
                    also.extend(all[..i].iter().zip(&tables).map(|(f, t)| format!("NOT ({})", inside(f, t, &|n| format!("t.{}", q(n))))));
                    arms.push(g.computed(e, &need, None, None, Some(also.join(" AND ")))?);
                    some.push(inside(f, &tables[i], &|name| q(&self.column(n, &at(e.span, &[name])))));
                }
                s += &self.temp(&format!("{t}_new"), &arms.join("\nUNION ALL\n"));
                limit = Some(format!("({})", some.join(" OR ")));
            } else {
                let mut first = String::new();
                let arms = causes.iter().map(|c| self.cause(c, n, &key, m, &busy, &made[..made.len() - 1], &mut first)).collect::<Result<Vec<_>>>()?;
                s += &first;
                s += &self.temp(&format!("{t}_keys"), &format!("SELECT DISTINCT * FROM (\n  {}\n) AS u", arms.join("\n  UNION ALL ")));
                if let Some((_, b)) = below {
                    let mine = |alias: &str| self.d.among(&key.iter().map(|k| format!("{alias}{k}")).collect::<Vec<_>>(), &format!("{t}_keys"), nulls);
                    let mut whole_groups = vec![];
                    for (i, g) in st.groups.iter().filter(|g| !g.is_empty()).enumerate() {
                        let c: Vec<String> = g.iter().map(|x| q(&self.column(b, x))).collect();
                        s += &self.temp(&format!("{t}_groups{i}"), &format!("SELECT DISTINCT {} FROM {} WHERE {}", c.join(", "), self.rows_of(&b.table), mine("")));
                        whole_groups.push(self.d.among(&c.iter().map(|c| format!("t.{c}")).collect::<Vec<_>>(), &format!("{t}_groups{i}"), g.iter().any(|x| self.nullable(x, e))));
                    }
                    let siblings = if st.groups.is_empty() { Some(mine("t.")) } else if whole_groups.len() < st.groups.len() { None } else { Some(format!("({})", whole_groups.join(" OR "))) };
                    let sql = compute(None, siblings)?;
                    s += &self.temp(&format!("{t}_new"), &if st.groups.is_empty() { sql } else { format!("SELECT * FROM (\n{sql}\n) AS r WHERE {}", mine("r.")) });
                } else {
                    let only = Only { cols: st.key.iter().map(|k| at(e.span, &[k])).collect(), keys: format!("{t}_keys") };
                    s += &self.temp(&format!("{t}_new"), &compute(Some(&only), None)?);
                }
            }
            let (compare, write) = self.apply(&n.table, &t, &key, &st.cols, known.as_ref(), limit, nulls, same, &n.stored);
            acts.push(Act::Ask(s + &compare));
            acts.extend(self.written(write));
            acts.push(note(&n.table, made_of(&st.cols, &n.stored), v));
        }
        // what stops this run is asked before any table changes that somebody reads
        let today = self.d.day(&self.today(ends));
        let stop = |table: &str| if accept { String::new() } else { format!("SELECT {} AS stop__ FROM {table};\n", self.d.stop(STOPPED)) };
        let rules: Vec<(String, String)> = self.p.claims.iter().map(|c| Ok((self.claim_words(c), self.claim_meaning(c)?))).collect::<Result<_>>()?;
        if m.distrust || m.made.get("(rules)") != Some(&rules) || self.news.values().any(|n| !n.quiet) {
            for (i, c) in self.p.claims.iter().enumerate() {
                let t = format!("rule{i}__");
                acts.push(Act::Ask(self.temp(&t, &self.broken(c, &today)?) + &format!("SELECT {i} AS held__, (SELECT count(*) FROM {t}) AS many__, * FROM {t} ORDER BY {}{} LIMIT 3;\n{}", self.d.sorted("apart__", true), (1..=c.question.by.len()).map(|n| format!(", {}", n + 2)).collect::<String>(), stop(&t))));
            }
        }
        if m.made.get("(rules)").map_or(&vec![], |r| r) != &rules {
            acts.push(note("(rules)", pairs(&rules), v));
        }
        // what people read is written once nothing can stop this run any more
        let mut then: Vec<Act> = vec![];
        let mut changed: BTreeSet<&String> = BTreeSet::new();
        for (i, o) in plan.outs.iter().enumerate() {
            let table = self.house(o);
            if o.o.question.each.is_some() {
                // rows of one entity are already kept: the table is a window on them
                let mut g = self.bare();
                g.nodes = self.nodes.clone();
                then.extend(self.view(&o.o.name, g.question(&o.o.question, None)?.sql, m, v));
                continue;
            }
            let (had, how) = m.had(&table);
            let was_view = had.as_ref().is_some_and(|c| c.iter().any(|c| c.0 == VIEW));
            let had = had.filter(|_| !was_view);
            let (known, moved) = if o.stored.is_some() || how.is_some() { (had, None) } else { self.renamed(&table, had.as_ref(), &o.cols, &o.asked.dims) };
            let same = how == o.stored.as_ref().map(|k| k.print.clone()) && known.as_ref().is_some_and(|k| o.cols.iter().all(|c| k.contains(c)));
            let homes: Vec<(&crate::sql::Read, usize)> = o.asked.reads.iter().map(|r| (r, self.home(r))).collect();
            let asks_new = !o.behind.iter().all(quiet);
            let touched = asks_new || o.over.as_ref().map_or_else(|| homes.iter().any(|(_, j)| busy.contains(j)), |(_, parts)| parts.iter().any(|p| changed.contains(p)));
            if same && !m.distrust && !touched && !(o.clock && m.now.as_ref() != Some(&self.p.now)) {
                if moved.is_some() {
                    acts.extend(self.moved(&table, &o.cols, moved));
                    acts.push(note(&table, made_of(&o.cols, &o.stored), v));
                }
                still += 1;
            } else {
                changed.insert(&o.o.name);
                let whole = m.distrust || !same || o.clock || asks_new || o.asked.dims.is_empty() || o.over.is_some();
                let t = format!("out{i}");
                let moved = self.moved(&table, &o.cols, moved);
                let key: Vec<String> = o.asked.dims.iter().map(|d| q(d)).collect();
                let nulls = o.asked.reads.iter().any(|r| r.dims.iter().any(|x| self.nullable(x, self.entity(&r.home))));
                let mut first = format!("-- {}{}\n", o.o.name, if whole { ": whole" } else { "" });
                if whole {
                    first += &self.temp(&format!("{t}_new"), &o.over.as_ref().map_or_else(|| self.question(&o.o.question, None).map(|a| a.sql), |o| Ok(self.parted(o)))?);
                } else {
                    let arms: Vec<String> = homes.iter().filter(|(_, j)| busy.contains(j)).map(|(r, j)| format!("SELECT {} FROM {}_diff", r.dims.iter().map(|x| q(&self.column(&self.nodes[*j], x))).collect::<Vec<_>>().join(", "), self.short(*j))).collect();
                    first += &self.temp(&format!("{t}_keys"), &format!("SELECT DISTINCT * FROM (\n  {}\n) AS u", arms.join("\n  UNION ALL ")));
                    first += &self.temp(&format!("{t}_new"), &self.question(&o.o.question, Some(&format!("{t}_keys")))?.sql);
                }
                let limit = (!whole).then(|| self.d.among(&key, &format!("{t}_keys"), nulls));
                let (compare, write) = self.apply(&table, &t, &key, &o.cols, known.as_ref(), limit, nulls, same, &o.stored);
                first += &compare;
                if same && let Some(moves) = self.closed(o, &t, &self.rows_of(&table), &today, &|_| true) {
                    let c = format!("{t}_closed");
                    first += &self.temp(&c, &moves);
                    first += &format!("SELECT '{}' AS held__, (SELECT count(*) FROM {c}) AS many__, * FROM {c} ORDER BY {}, number__, since__ LIMIT 3;\n{}", o.o.name, self.d.sorted("abs(is__ - was__)", true), stop(&c));
                }
                // one that is made of other tables comes after them
                let place = if o.over.is_some() { &mut then } else { &mut acts };
                place.extend(moved.into_iter().chain([Act::Ask(first)]));
                if table == o.o.name {
                    then.push(Act::Place { name: table.clone(), was_view });
                }
                then.extend(self.written(write));
                then.push(note(&table, made_of(&o.cols, &o.stored), v));
            }
            if table != o.o.name {
                then.extend(self.view(&o.o.name, format!("SELECT {} FROM {}", o.cols.iter().map(|c| q(&c.0)).collect::<Vec<_>>().join(", "), self.d.stored(&table)), m, v));
            }
        }
        acts.extend(then);
        // an object that reads what has changed is told of it after the run; if that fails, the next run remembers it
        let mut due: BTreeSet<String> = m.due.iter().filter(|d| self.p.object(d).is_some()).cloned().collect();
        for o in self.p.objects.iter().filter(|o| o.late) {
            let shown = |r: &String| self.p.outputs.iter().find(|t| t.name == *r).is_some_and(|t| t.question.each.as_ref().map_or(changed.contains(&t.name), |e| busy.iter().any(|j| self.nodes[*j].entity == *e)));
            if o.reads.iter().any(|r| shown(r) || due.contains(r) || self.p.source(r).is_some() && !quiet(r)) {
                due.insert(o.name.clone());
            }
        }
        if !due.is_empty() || !m.due.is_empty() {
            acts.push(note("(due)", due.iter().cloned().collect::<Vec<_>>().join(","), 2 * v));
        }
        // what this program does not speak of is not kept up to date from now on: should it come back, it is made anew
        let ours: BTreeSet<String> = self.nodes.iter().map(|n| n.table.clone()).chain(plan.outs.iter().flat_map(|o| [self.house(o), o.o.name.clone()])).chain(self.p.objects.iter().map(|o| o.name.clone())).collect();
        for gone in m.made.keys().filter(|t| !ours.contains(*t) && *t != "(rules)") {
            let ours = gone.starts_with(&format!("{HOUSE}."));
            if !ours {
                said.push(format!("note: {gone} is not in these files any more, it stays as the last run left it"));
            }
            acts.push(Act::Forget { name: gone.clone(), ours });
        }
        if still > 0 {
            said.push(format!("{still} more had nothing new"));
        }
        acts.push(Act::Seen(ends.iter().map(|(n, e)| Seen { source: n.clone(), by: e.by.clone(), upto: e.upto.clone(), before: e.before, at: e.at, since: e.since.clone(), print: e.print.clone() }).collect()));
        acts.push(note("(now)", self.p.now.clone(), v));
        if !m.stopped.is_empty() {
            acts.push(note("(stopped)", String::new(), m.noted + 1));
        }
        self.touched.borrow_mut().clear();
        Ok((self.d.refresh(&acts, v) + &self.late(ends)?, said, due))
    }

    /// The day of the newest arrival: what is over is judged by the data, so that an old day can be run again.
    fn today(&self, ends: &BTreeMap<String, End>) -> String {
        let day = |t: &str| t.len() >= 10 && t.as_bytes()[..10].iter().enumerate().all(|(i, b)| if i == 4 || i == 7 { *b == b'-' } else { b.is_ascii_digit() });
        ends.values().map(|e| e.upto.as_str()).filter(|t| day(t)).max().unwrap_or(&self.p.now)[..10].to_string()
    }

    /// The groups for which a rule about numbers does not hold, among those that are old enough. What is not known yet breaks no rule.
    pub fn broken(&self, c: &'a Claim, today: &str) -> Result<String> {
        let asked = self.question(&c.question, None)?;
        let float = |x: &str| self.d.real(x);
        let ty = |i: usize| self.types.borrow_mut().number(&c.question.items[i].expr, None).map(|i| i.ty);
        let (l, r) = (ty(0)?, ty(1)?);
        let numbers = [l, r].iter().all(|t| matches!(t, Ty::Int | Ty::Dec | Ty::Float));
        let apart = if numbers { format!("{} - {}", float("left__"), float("right__")) } else { "0".into() };
        let most = format!("greatest(abs({}), abs({}))", float("left__"), float("right__"));
        let room = match &c.within {
            Some((n, true)) => Some(format!("{n} / 100.0 * {most}")),
            Some((n, false)) => Some(n.clone()),
            // the last digits of a sum of floats depend on the order of its rows
            None => (numbers && (l == Ty::Float || r == Ty::Float)).then(|| format!("1e-9 * {most}")),
        };
        let bad = match (&room, c.op) {
            (None, op) => format!("NOT (left__ {op} right__)"),
            (Some(n), "=") => format!("abs({apart}) > {n}"),
            (Some(n), "<") => format!("{apart} >= {n}"),
            (Some(n), "<=") => format!("{apart} > {n}"),
            (Some(n), ">") => format!("{apart} <= -({n})"),
            (Some(n), _) => format!("{apart} < -({n})"),
        };
        // behind the two sides stand the last days of their things
        let last: Vec<String> = asked.numbers[2..].iter().map(|n| q(n)).collect();
        let old = match &last[..] {
            [] => String::new(),
            l => format!(" AND {} <= {}", if l.len() == 1 { l[0].clone() } else { format!("greatest({})", l.join(", ")) }, self.d.sooner(today, c.after, "DAY")),
        };
        let shown: Vec<String> = asked.dims.iter().map(|d| q(d)).chain(["left__", "right__"].map(str::to_string)).collect();
        Ok(format!("SELECT {}, abs({apart}) AS apart__ FROM (\n{}\n) AS n WHERE {bad}{old}", shown.join(", "), asked.sql))
    }

    /// A rule about numbers in the words of its author, or as it was written.
    pub fn claim_words(&self, c: &Claim) -> String {
        c.words.clone().unwrap_or_else(|| c.text())
    }

    /// Two rules with one fingerprint stop the same groups.
    pub fn claim_meaning(&self, c: &'a Claim) -> Result<String> {
        Ok(fingerprint(&format!("{}|{}|{:?}|{}", self.asked_meaning(&c.question)?, c.op, c.within, c.after)))
    }

    /// Months that were over and move all the same: longer ago than the table says, and by more than it says. `judged`: these numbers.
    pub fn closed(&self, o: &Out<'a>, t: &str, was: &str, today: &str, judged: &dyn Fn(&String) -> bool) -> Option<String> {
        let question = &o.o.question;
        let (at, word) = Checker::time_dim(question)?;
        let c = o.o.closes.clone().unwrap_or(Closes { after: 35, moves: "1".into() });
        let span = match word.as_str() {
            "quarter" | "year" => word.as_str(),
            _ => "month",
        };
        let day = q(&o.asked.dims[at]);
        let mut arms = vec![];
        for (n, i) in o.asked.numbers.iter().zip(&question.items) {
            let mut types = self.types.borrow_mut();
            // what waits is there to move
            if matches!(&i.expr.e, E::Call(c) if c.name == "waiting") || !judged(n) {
                continue;
            }
            let Ok(info) = types.number(&i.expr, None) else { continue };
            if types.adds(&i.expr, None, &info).is_err() {
                continue;
            }
            // amounts in several currencies: each group for itself
            let others: Vec<String> = if info.unit.keys().any(|u| u.starts_with('@')) { o.asked.dims.iter().enumerate().filter(|(j, _)| *j != at).map(|(_, d)| q(d)).collect() } else { vec![] };
            let group: Vec<String> = [self.d.begin(span, &day)].into_iter().chain(others.iter().cloned()).collect();
            let float = |x: String| self.d.real(&format!("coalesce({x}, 0)"));
            let names: Vec<String> = (0..group.len()).map(|j| format!("g{j}__")).collect();
            let v = ours("v", o.asked.dims.iter());
            let keys = group.iter().zip(&names).map(|(g, n)| format!("{g} AS {n}")).collect::<Vec<_>>().join(", ");
            arms.push(format!(
                "SELECT '{n}' AS number__, m.g0__ AS since__, w.{v} AS was__, w.{v} + m.{v} AS is__ FROM (SELECT {keys}, {} AS {v} FROM {t}_diff GROUP BY {}) AS m JOIN (SELECT {keys}, {} AS {v} FROM {} GROUP BY {}) AS w ON {}",
                float(format!("sum(CASE WHEN is_new__ = 1 THEN {0} ELSE -{0} END)", q(n))),
                names.join(", "),
                float(format!("sum({})", q(n))),
                was,
                names.join(", "),
                names.iter().map(|n| if n == "g0__" { format!("m.{n} = w.{n}") } else { self.d.alike(&format!("m.{n}"), &format!("w.{n}")) }).collect::<Vec<_>>().join(" AND ")
            ));
        }
        (!arms.is_empty()).then(|| {
            format!(
                "SELECT *, '{span}' AS span__ FROM (\n  {}\n) AS u WHERE abs(is__ - was__) > abs(was__) * {} / 100.0 AND {} <= {today}",
                arms.join("\n  UNION ALL "),
                c.moves,
                self.d.later(&self.d.later("since__", 1, &span.to_uppercase()), c.after, "DAY")
            )
        })
    }

    /// Rows that wait longer than anybody should: for a partner, or for a value of their own.
    fn late(&self, ends: &BTreeMap<String, End>) -> Result<String> {
        let mut s = String::new();
        let mut top: BTreeMap<&str, &Node> = BTreeMap::new();
        for n in &self.nodes {
            if top.get(n.entity.as_str()).is_none_or(|o| o.level < n.level) {
                top.insert(&n.entity, n);
            }
        }
        for (name, n) in top {
            let e = self.entity(name);
            let From::Source { name: source, .. } = &e.from else { continue };
            // without a row there is no time of the newest one, and nothing that could wait
            let (Some(from), Some(end)) = (self.p.source(source), ends.get(source).filter(|e| !e.upto.is_empty())) else { continue };
            let Some(arrives) = from.arrives.as_ref().filter(|_| e.key.iter().all(|k| from.columns.iter().any(|c| c.name == *k))) else { continue };
            // for what, and the column that hangs on as little else as possible
            let mut waits: BTreeMap<String, (usize, &Col)> = BTreeMap::new();
            for c in &n.cols {
                let Ok(i) = self.types.borrow_mut().value(crate::check::kept(c.x.clone()), e) else { continue };
                let all: Vec<&String> = i.gaps.iter().filter(|g| g.1 == Absent::Wait).map(|g| &g.0).collect();
                for g in &all {
                    if waits.get(*g).is_none_or(|w| w.0 > all.len()) {
                        waits.insert((*g).clone(), (all.len(), c));
                    }
                }
            }
            let key: Vec<String> = e.key.iter().map(|k| q(k)).collect();
            let kept: Vec<String> = e.key.iter().map(|k| format!("{} AS {}", q(&self.column(n, &at(e.span, &[k]))), q(k))).collect();
            let counts = self.counted(e).map(|c| format!(" AND {}", q(&self.column(n, &c)))).unwrap_or_default();
            for (what, (_, c)) in waits {
                if std::env::var("TELL").is_ok() {
                    eprintln!("{name} waits for {what}: {}", c.name);
                }
                let what = what.rsplit('.').next().unwrap_or(&what).to_string();
                let days = e.links.iter().find(|l| l.name == what).and_then(|l| l.patience).unwrap_or(3);
                let limit = self.d.long_before(&end.upto, days);
                s += &format!(
                    "SELECT '{name}' AS late__, '{what}' AS for__, {days} AS days__, count(*) AS many__, min(a__) AS since__ FROM (SELECT min(s.{by}) AS a__ FROM (SELECT DISTINCT {} FROM {} WHERE {} IS NULL{counts}) AS w JOIN {source} AS s ON {} GROUP BY {}) AS l WHERE a__ < {limit} HAVING count(*) > 0;\n",
                    kept.join(", "),
                    self.d.stored(&n.table),
                    q(&c.name),
                    key.iter().map(|k| format!("s.{k} = w.{k}")).collect::<Vec<_>>().join(" AND "),
                    key.iter().map(|k| format!("w.{k}")).collect::<Vec<_>>().join(", "),
                    by = q(arrives),
                );
            }
        }
        Ok(s)
    }

    /// All objects know of this run.
    pub fn told(&self, m: &Memory) -> String {
        self.d.note("(due)", "", 2 * (m.version + 1) + 1)
    }

    /// Remember where this run was stopped, so that the next one still judges its rows on their own.
    pub fn stop(&self, m: &Memory, ends: &BTreeMap<String, End>) -> String {
        let new = ends.iter().filter(|(s, _)| self.news.get(*s).is_some_and(|n| !n.quiet && n.after.is_some())).map(|(s, e)| (s.clone(), e.upto.clone()));
        let mut all = m.stopped.clone();
        for b in new {
            if !all.contains(&b) {
                all.push(b);
            }
        }
        if all.len() == m.stopped.len() { String::new() } else { self.d.note("(stopped)", &pairs(&all[all.len().saturating_sub(100)..]), m.noted + 1) }
    }

    /// Somebody has looked at these sources: their numbers are of another size from now on, and that is right.
    pub fn accept(&self, m: &Memory, sources: &BTreeSet<String>) -> String {
        let new: Vec<(String, String)> = sources.iter().filter_map(|s| Some((s.clone(), m.seen.get(s)?.upto.clone()))).collect();
        // a mark in one column says nothing about another one
        let holds = |s: &String| self.p.source(s).is_none_or(|p| p.arrives.as_ref() == m.seen.get(s).map(|e| &e.by));
        let all: Vec<(String, String)> = m.units.iter().filter(|(s, _)| !sources.contains(*s) && holds(s)).map(|(s, b)| (s.clone(), b.clone())).chain(new).collect();
        if sources.is_empty() && all.len() == m.units.len() { String::new() } else { self.d.note("(units)", &pairs(&all), m.noted + 1) }
    }

    /// Of a source that merges: the entity whose rows are all of its keys, and where they are stored.
    pub fn whole_source(&self, source: &str) -> Option<(&'a Entity, &Node)> {
        self.p.source(source).filter(|s| s.merges)?;
        self.nodes.iter().filter(|n| n.level == 0).find_map(|n| {
            let e = self.entity(&n.entity);
            matches!(&e.from, From::Source { name, only: None, .. } if name == source).then_some((e, n))
        })
    }

    /// What a refresh of this program would remember of its tables.
    pub fn remembers(&self, plan: &Plan<'a>) -> Result<Memory> {
        let mut m = Memory { version: 1, now: Some(self.p.now.clone()), ..Memory::default() };
        let how = |cols: &[(String, String)], stored: &Option<Kept>| cols.iter().cloned().chain(stored.iter().map(|k| (STORED.to_string(), k.print.clone()))).collect::<Vec<_>>();
        for st in &plan.steps {
            let n = &self.nodes[st.node];
            m.made.insert(n.table.clone(), how(&st.cols, &n.stored));
        }
        for o in &plan.outs {
            let cols = if o.o.question.each.is_some() { vec![(VIEW.to_string(), self.print(o.o)?)] } else { how(&o.cols, &o.stored) };
            m.made.insert(self.house(o), cols);
        }
        Ok(m)
    }

    /// What a change of the program does to one of its tables, where `m` says what is there.
    pub fn fate(&self, table: &str, m: &Memory, cols: &[(String, String)], key: &[String], stored: &Option<Kept>) -> String {
        let (had, how) = m.had(table);
        let Some(had) = had else { return "new".into() };
        if how != stored.as_ref().map(|k| k.print.clone()) {
            return "built again: it is stored in another way".into();
        }
        let other: Vec<&str> = cols.iter().filter(|c| !had.iter().any(|h| h.1 == c.1)).map(|c| c.0.as_str()).collect();
        if !other.is_empty() {
            return if other.len() == cols.len() { "built again: its rows are others".into() } else { format!("built again: {} say{} something else", other.join(", "), if other.len() == 1 { "s" } else { "" }) };
        }
        let (now, moved) = if stored.is_some() { (Some(had.clone()), None) } else { self.renamed(table, Some(&had), cols, key) };
        if !now.is_some_and(|k| cols.iter().all(|c| k.contains(c))) {
            return "built again: a part of its key has another name".into();
        }
        let names: Vec<String> = cols.iter().filter(|c| !had.contains(c)).filter_map(|c| had.iter().find(|h| h.1 == c.1).map(|h| format!("{} is called {} now", h.0, c.0))).collect();
        match (moved.is_none(), names.is_empty()) {
            (true, _) => "nothing to do".into(),
            (_, true) => "a column goes, nothing is built".into(),
            _ => format!("{}, nothing is built", names.join(", ")),
        }
    }

    /// Where an output is kept. In some databases the name that people read is a view on it.
    pub fn house(&self, o: &Out) -> String {
        self.d.house(&o.o.name).filter(|_| o.o.question.each.is_none()).unwrap_or_else(|| o.o.name.clone())
    }

    fn home(&self, r: &crate::sql::Read) -> usize {
        let n = self.node(&r.home, &r.need.iter().collect::<Vec<_>>()).expect("planned");
        self.nodes.iter().position(|m| m.table == n.table).expect("one of them")
    }

    fn short(&self, node: usize) -> String {
        self.nodes[node].table.rsplit('.').next().unwrap_or_default().to_string()
    }

    fn temp(&self, name: &str, sql: &str) -> String {
        format!("{}\n{sql};\n", self.d.temp(name))
    }

    /// A view, made again only if it says something else.
    fn view(&self, name: &str, sql: String, m: &Memory, version: u64) -> Vec<Act> {
        let print = vec![(VIEW.to_string(), fingerprint(&sql))];
        let had = m.made.get(name);
        if had == Some(&print) && !m.distrust {
            return vec![];
        }
        vec![Act::View { name: name.to_string(), sql, was_table: had.is_some_and(|h| h[0].0 != VIEW) }, Act::Note { name: name.to_string(), text: pairs(&print), version }]
    }

    pub fn column(&self, n: &Node, x: &X) -> String {
        n.cols.iter().find(|c| canon(&c.x) == canon(x)).map(|c| c.name.clone()).unwrap_or_else(|| panic!("`{}` is not kept in {}", canon(x), n.table))
    }

    /// The keys of rows that may have changed for this cause. `first`: statements that must run before.
    #[allow(clippy::too_many_arguments)]
    fn cause(&self, c: &Cause, n: &Node, key: &[String], m: &Memory, busy: &BTreeSet<usize>, made: &[usize], first: &mut String) -> Result<String> {
        let keys = key.join(", ");
        let e = self.entity(&n.entity);
        Ok(match c {
            Cause::Rows { source } => format!("SELECT {} FROM {source} WHERE {}", if matches!(e.from, From::Source { .. }) { self.key_columns(e) } else { keys }, self.news.get(source).map_or("true".into(), |n| n.fresh.clone())),
            Cause::Round { node, groups } => {
                let b = &self.nodes[*node];
                let mut v = vec![format!("SELECT {keys} FROM {}_diff", self.short(*node))];
                for g in groups {
                    let c: Vec<String> = g.iter().map(|x| q(&self.column(b, x))).collect();
                    let of = if g.is_empty() { format!("(SELECT count(*) FROM {}_diff) > 0", self.short(*node)) } else { self.d.among(&c, &format!("(SELECT {} FROM {}_diff)", c.join(", "), self.short(*node)), g.iter().any(|x| self.nullable(x, e))) };
                    v.push(format!("SELECT {keys} FROM {} WHERE {of}", self.rows_of(&b.table)));
                }
                v.join("\n  UNION ALL ")
            }
            Cause::Partner { keys: on, as_of, from, link } => {
                let c: Vec<String> = on.iter().map(|x| q(&self.column(n, x))).collect();
                let changed = match from {
                    Changed::Stored(j, used) => self.used(*j, used),
                    Changed::Arrived { entity, values, .. } => self.arrived(self.entity(entity), values, &mut BTreeSet::new()).expect("asked when it was planned"),
                };
                let when = match as_of {
                    None => format!("{} IN ({changed})", tuple(&c)),
                    Some(t) => since(&c, &q(&self.column(n, t)), &changed),
                };
                format!("SELECT {keys} FROM {} WHERE {when} /* {link} */", self.rows_of(&n.table))
            }
            Cause::Pairs { sides, clock } => {
                if let Some(days) = self.other_days(e, n, sides[0], m, *clock, busy, first) {
                    return Ok(days);
                }
                let g = self.from_made(made);
                let need: Vec<(String, X)> = e.key.iter().map(|k| (k.clone(), at(e.span, &[k]))).collect();
                let now = g.compute(e, &need, None, None)?;
                let mut arms = vec![];
                for j in sides.iter().filter(|j| busy.contains(j)) {
                    let side = &self.nodes[*j];
                    let s = self.entity(&side.entity);
                    let nulls = s.key.iter().any(|k| self.nullable(&at(s.span, &[k]), s));
                    let names: Vec<String> = s.key.iter().map(|k| q(&self.column(side, &at(s.span, &[k])))).collect();
                    let had: Vec<String> = s.key.iter().map(|k| q(&self.column(n, &at(e.span, &[k])))).collect();
                    let changed = format!("(SELECT {} FROM {}_diff)", names.join(", "), self.short(*j));
                    arms.push(format!("SELECT {keys} FROM {} WHERE {}", self.rows_of(&n.table), self.d.among(&had, &changed, nulls)));
                    let has: Vec<String> = s.key.iter().map(|k| q(k)).collect();
                    arms.push(format!("SELECT {} FROM (\n{now}\n) AS now_{} WHERE {}", e.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", "), side.entity, self.d.among(&has, &changed, nulls)));
                }
                arms.join("\n  UNION ALL ")
            }
            Cause::Clock { values } => {
                let was = self.moment(m.now.as_deref().unwrap_or_default());
                let other: Vec<String> = values
                    .iter()
                    .map(|v| {
                        let old = v.replace(&self.moment(&self.p.now), &was);
                        self.d.other(&[old], std::slice::from_ref(v))
                    })
                    .collect();
                format!("SELECT {} FROM {} WHERE {}", key.iter().map(|k| format!("t.{k}")).collect::<Vec<_>>().join(", "), self.d.aliased(&self.rows_of(&n.table)), other.join(" OR "))
            }
            Cause::Text { .. } => unreachable!("then it is made whole"),
            Cause::Follow { node, .. } => {
                // the rows that had these values, and those that have them now
                let step = Step { node: 0, key: vec![], cols: vec![], causes: vec![], whole: None, groups: vec![], direct: BTreeSet::new(), note: None };
                let f = self.followed(&step, &[c])?.remove(0);
                let table = format!("{}_follow_{}", n.table.rsplit('.').next().unwrap_or_default(), node.map_or("s".to_string(), |j| j.to_string()) + &first.matches("_follow_").count().to_string());
                *first += &self.temp(&table, &f.values);
                let nulls = f.names.iter().any(|n| self.nullable(&at(e.span, &[n]), e));
                let had: Vec<String> = f.names.iter().map(|name| q(&self.column(n, &at(e.span, &[name])))).collect();
                let has: Vec<String> = f.names.iter().map(|n| format!("t.{}", q(n))).collect();
                let mut g = self.from_made(made);
                g.limits = f.limits(e, &table);
                let need: Vec<(String, X)> = e.key.iter().map(|k| (k.clone(), at(e.span, &[k]))).collect();
                format!("SELECT {keys} FROM {} WHERE {}\n  UNION ALL {}", self.rows_of(&n.table), self.d.among(&had, &table, nulls), g.computed(e, &need, None, None, Some(self.d.among(&has, &table, nulls)))?)
            }
            Cause::Child { node, keys: on } => self.changed(*node, on, key),
        })
    }

    /// These values of the rows that have changed, under other names.
    fn changed(&self, node: usize, values: &[X], names: &[String]) -> String {
        let cols: Vec<(String, String)> = values.iter().map(|x| q(&self.column(&self.nodes[node], x))).zip(names.iter().cloned()).collect();
        let (of, t) = if hides(&cols) { ("t.", " AS t") } else { ("", "") };
        format!("SELECT {} FROM {}_diff{t}", cols.iter().map(|(c, n)| format!("{of}{c} AS {n}")).collect::<Vec<_>>().join(", "), self.short(node))
    }

    /// The sources as this run sees them, and what it has made already.
    fn from_made(&self, made: &[usize]) -> Gen<'a> {
        let mut g = self.bare();
        g.nodes = made.iter().map(|i| self.nodes[*i].clone()).collect();
        g.touched = self.touched.clone();
        g
    }

    /// From here on the questions of this run read a table as the run leaves it.
    fn touch(&self, table: &str, was: &str, w: Option<&Write>) {
        let now = self.d.touched(table, was, w);
        self.touched.borrow_mut().insert(table.to_string(), now);
    }

    /// Its columns are called otherwise from here on.
    fn moved(&self, table: &str, cols: &[(String, String)], act: Option<Act>) -> Option<Act> {
        let Some(Act::Reshape { rename, .. }) = &act else { return act };
        let one = |(now, _): &(String, String)| rename.iter().find(|r| r[2] == *now).map_or_else(|| format!("t.{}", q(now)), |r| format!("t.{} AS {}", q(&r[0]), q(now)));
        let was = format!("(SELECT {} FROM {})", cols.iter().map(one).collect::<Vec<_>>().join(", "), self.d.aliased(&self.d.stored(table)));
        self.touch(table, &was, None);
        act
    }

    fn written(&self, w: Write) -> [Act; 2] {
        self.touch(&w.table, &self.rows_of(&w.table), Some(&w));
        let told = format!("SELECT '{}' AS made, (SELECT count(*) FROM {1}_new) AS computed, (SELECT count(*) FROM {1}_chg) AS changed;\n", w.table, w.temp);
        [Act::Write(w), Act::Ask(told)]
    }

    /// The question of a table that is made of others, which this run may have changed.
    fn parted(&self, (sql, names): &(String, Vec<String>)) -> String {
        let rows = |name: &String| self.touched.borrow().get(&self.d.house(name).unwrap_or_else(|| name.clone())).cloned().unwrap_or_else(|| name.clone());
        names.iter().enumerate().fold(sql.clone(), |s, (i, n)| s.replace(&format!("⟦{i}⟧"), &rows(n)))
    }

    /// By which values has something changed that the text follows? One answer for all that is followed by the same names;
    /// what is quiet itself is limited to them too.
    pub fn followed(&self, st: &Step, causes: &[&Cause]) -> Result<Vec<Followed>> {
        let mut out: Vec<(Followed, Vec<String>)> = vec![];
        for c in causes {
            let Cause::Follow { input, node, by, names } = c else { continue };
            let arm = match node {
                Some(j) => self.changed(*j, by, &names.iter().map(|n| q(n)).collect::<Vec<_>>()),
                None => {
                    let rows = crate::check::rows_of(self.p, input).expect("a source");
                    let v = |of| by.iter().zip(names).map(|(x, n)| Ok((self.of(of, x, rows)?, q(n)))).collect::<Result<Vec<_>>>();
                    let list = |v: Vec<(String, String)>| v.iter().map(|(x, n)| format!("{x} AS {n}")).collect::<Vec<_>>().join(", ");
                    let (fresh, bound) = self.news.get(input).map_or(("true".into(), "true".into()), |n| (n.fresh.clone(), n.bound.clone()));
                    let cond = if in_key(rows, by) {
                        fresh
                    } else {
                        // a row that came again: the values it had before have changed too
                        let key: Vec<String> = rows.key.iter().map(|k| q(k)).collect();
                        let again = self.d.among(&key, &format!("(SELECT {} FROM {input} WHERE {fresh})", key.join(", ")), rows.key.iter().any(|k| self.nullable(&at(rows.span, &[k]), rows)));
                        format!("{bound} AND {again}")
                    };
                    // `shop AS id`: the condition means the `id` of the source
                    if v("")?.iter().any(|(x, n)| x != n && self.p.source(input).is_some_and(|s| s.columns.iter().any(|c| q(&c.name) == *n))) {
                        format!("SELECT {} FROM (SELECT * FROM {input} WHERE {cond}) AS t", list(v("t.")?))
                    } else {
                        format!("SELECT {} FROM {input} WHERE {cond}", list(v("")?))
                    }
                }
            };
            match out.iter_mut().find(|f| f.0.names == *names) {
                Some(f) => f.1.push(arm),
                None => out.push((Followed { names: names.clone(), values: String::new(), inputs: vec![] }, vec![arm])),
            }
        }
        Ok(out
            .into_iter()
            .map(|(mut f, arms)| {
                f.values = format!("SELECT DISTINCT * FROM (\n  {}\n) AS u", arms.join("\n  UNION ALL "));
                f.inputs = st.causes.iter().chain(causes.iter().copied()).filter_map(|c| if let Cause::Follow { input, by, names, .. } = c { Some((input.clone(), by.clone())).filter(|_| *names == f.names) } else { None }).collect();
                f
            })
            .collect())
    }

    /// Partners that came, went, or have another of these values.
    fn used(&self, j: usize, values: &[X]) -> String {
        let to = &self.nodes[j];
        let e = self.entity(&to.entity);
        let key: Vec<String> = e.key.iter().map(|k| q(&self.column(to, &at(e.span, &[k])))).collect();
        let mut cols: Vec<String> = vec![];
        for c in values.iter().map(|x| q(&self.column(to, x))) {
            if !key.contains(&c) && !cols.contains(&c) {
                cols.push(c);
            }
        }
        let k = key.join(", ");
        let all = format!("SELECT {k} FROM {}_diff", self.short(j));
        if cols.len() + key.len() == to.cols.len() {
            return all; // one of them did change
        }
        let other = if cols.is_empty() { String::new() } else { format!(" OR min({0}) <> max({0})", self.d.hash(&cols)) };
        format!("{all} GROUP BY {k} HAVING count(*) = 1{other}")
    }

    /// Of a thing and its days: the days by which its old and its new span differ. A longer subscription is a few new days, not all of them again.
    #[allow(clippy::too_many_arguments)]
    fn other_days(&self, e: &'a Entity, n: &Node, j: usize, m: &Memory, clock: bool, busy: &BTreeSet<usize>, first: &mut String) -> Option<String> {
        let side = &self.nodes[j];
        let s = self.entity(&side.entity);
        let d = self.short(j);
        let (counts, lo, hi, single) = self.span_of(e, side)?;
        let single = if single.is_empty() { "0".into() } else { self.d.hash(&single) };
        let keys: Vec<String> = s.key.iter().map(|k| q(&self.column(side, &at(s.span, &[k])))).collect();
        let names: Vec<String> = s.key.iter().map(|k| q(k)).collect();
        let all = names.join(", ");
        let nulls = s.key.iter().any(|k| self.nullable(&at(s.span, &[k]), s));
        let (now, was) = (self.moment(&self.p.now), self.moment(m.now.as_deref().unwrap_or_default()));
        let image = |new: bool, from: &str| {
            let then = |x: &String| if new || !clock { x.clone() } else { x.replace(&now, &was) };
            let (counts, lo, hi) = (then(&counts), then(&lo), then(&hi));
            let named: Vec<String> = keys.iter().zip(&names).map(|(k, n)| format!("t.{k} AS {n}")).collect();
            let day = |d: &str| format!("CASE WHEN {counts} AND {lo} <= {hi} THEN {d} END");
            format!("SELECT {}, {} AS new__, {} AS lo__, {} AS hi__, {} AS single__ FROM {from}", named.join(", "), u8::from(new), day(&lo), day(&hi), then(&single))
        };
        let images = if !clock {
            vec![image(true, &format!("{d}_diff AS t WHERE t.is_new__ = 1")), image(false, &format!("{d}_diff AS t WHERE t.is_new__ = 0"))]
        } else {
            let kept = self.d.aliased(&self.rows_of(&side.table));
            let changed = self.d.among(&keys.iter().map(|k| format!("t.{k}")).collect::<Vec<_>>(), &format!("{d}_chg"), nulls);
            if busy.contains(&j) {
                vec![image(true, &kept), image(false, &format!("{kept} WHERE NOT ({changed})")), image(false, &format!("{d}_old AS t WHERE {changed}"))]
            } else {
                vec![image(true, &kept), image(false, &kept)]
            }
        };
        let spans = format!("{}_spans", n.table.rsplit('.').next().unwrap_or_default());
        let of = |new: u8, c: &str| format!("max(CASE WHEN new__ = {new} THEN {c} END)");
        *first += &self.temp(
            &spans,
            &format!(
                "SELECT {all}, {} AS nl__, {} AS nh__, {} AS ol__, {} AS oh__, min(single__) <> max(single__) AS apart__ FROM (\n  {}\n) AS i GROUP BY {all}",
                of(1, "lo__"),
                of(1, "hi__"),
                of(0, "lo__"),
                of(0, "hi__"),
                images.join("\n  UNION ALL ")
            ),
        );
        // two spans that meet differ at their two ends, others differ in every day
        let far = "apart__ OR nl__ > oh__ OR ol__ > nh__";
        let ends = format!(
            "SELECT {all}, CASE WHEN ol__ IS NULL THEN nl__ WHEN nl__ IS NULL THEN ol__ WHEN {far} THEN nl__ ELSE least(nl__, ol__) END AS lo__, CASE WHEN ol__ IS NULL THEN nh__ WHEN nl__ IS NULL THEN oh__ WHEN {far} THEN nh__ ELSE greatest(nl__, ol__) - 1 END AS hi__ FROM {spans}\n  \
             UNION ALL SELECT {all}, CASE WHEN {far} THEN ol__ ELSE least(nh__, oh__) + 1 END AS lo__, CASE WHEN {far} THEN oh__ ELSE greatest(nh__, oh__) END AS hi__ FROM {spans} WHERE nl__ IS NOT NULL AND ol__ IS NOT NULL"
        );
        let cols: Vec<String> = e.key.iter().map(|k| if s.key.contains(k) { q(k) } else { format!("{} AS {}", self.d.each_day("lo__", "hi__"), q(k)) }).collect();
        Some(format!("SELECT {} FROM (\n  {ends}\n) AS s WHERE lo__ <= hi__", cols.join(", ")))
    }

    /// `t_new` against what is stored: the tables that say what differs, with both versions of it for whoever reads this table, and what is to be written.
    #[allow(clippy::too_many_arguments)]
    fn apply(&self, table: &str, t: &str, key: &[String], cols: &[(String, String)], old: Option<&Vec<(String, String)>>, limit: Option<String>, nulls: bool, same: bool, stored: &Option<Kept>) -> (String, Write) {
        let names: Vec<String> = cols.iter().map(|c| q(&c.0)).collect();
        // other rows than before: whoever reads them is made whole, nobody needs to know what they were
        let old = old.filter(|o| cols.iter().any(|c| o.contains(c)) && cols.iter().filter(|c| key.contains(&q(&c.0))).all(|c| o.contains(c)));
        // whoever reads a column whose meaning changed is made whole anyway: the others only ask about the rest
        let kept: Vec<String> = cols.iter().filter(|c| old.is_none_or(|o| o.contains(c))).map(|c| q(&c.0)).collect();
        let all = names.join(", ");
        let mut s = String::new();
        // the first time there is nothing old
        let old_rows = match old {
            None => format!("SELECT {all} FROM {t}_new WHERE false"),
            Some(o) => {
                let cols: Vec<String> = cols.iter().map(|c| if o.contains(c) { q(&c.0) } else { format!("NULL AS {}", q(&c.0)) }).collect();
                let limit = limit.filter(|_| !key.is_empty()).map(|l| format!(" WHERE {l}")).unwrap_or_default();
                // the second arm has no rows, it gives the type to a column that was not there
                let typed = if kept.len() < names.len() { format!(" UNION ALL SELECT {all} FROM {t}_new WHERE false") } else { String::new() };
                format!("SELECT {} FROM {}{limit}{typed}", cols.join(", "), self.rows_of(table))
            }
        };
        s += &self.temp(&format!("{t}_old"), &old_rows);
        // without groups there is one row, and every row of both sides belongs to it
        let one = ours("one", cols.iter().map(|c| &c.0));
        let k = if key.is_empty() { format!("1 AS {one}") } else { key.join(", ") };
        let g = if key.is_empty() { one } else { key.join(", ") };
        let both = if stored.is_some() {
            // the table may have other types than what is computed: both sides get one type first
            format!("SELECT {k}, {} AS h__ FROM (SELECT {all} FROM {t}_new UNION ALL SELECT {all} FROM {t}_old) AS u", self.d.hash(&kept))
        } else {
            format!("SELECT {k}, {0} AS h__ FROM {t}_new UNION ALL SELECT {k}, {0} AS h__ FROM {t}_old", self.d.hash(&kept))
        };
        s += &self.temp(&format!("{t}_chg"), &format!("SELECT {g} FROM ({both}) AS b GROUP BY {g} HAVING count(*) = 1 OR min(h__) <> max(h__)"));
        let among = if key.is_empty() { format!("(SELECT count(*) FROM {t}_chg) > 0") } else { self.d.among(key, &format!("{t}_chg"), nulls) };
        s += &self.temp(&format!("{t}_diff"), &format!("SELECT {all}, 1 AS is_new__ FROM {t}_new WHERE {among} UNION ALL SELECT {all}, 0 AS is_new__ FROM {t}_old WHERE {among}"));
        (s, Write { table: table.to_string(), temp: t.to_string(), key: key.to_vec(), cols: names, changed: among, nulls, same, stored: stored.clone() })
    }

    /// A column that only got another name, or that nobody needs any more, is no reason to compute anything.
    /// Returns the columns as they are now, and what makes it so.
    fn renamed(&self, table: &str, had: Option<&Vec<(String, String)>>, now: &[(String, String)], key: &[String]) -> (Option<Vec<(String, String)>>, Option<Act>) {
        let Some(had) = had else { return (None, None) };
        if !now.iter().all(|c| had.iter().any(|h| h.1 == c.1)) || now.iter().all(|c| had.contains(c)) && now.len() == had.len() {
            return (Some(had.clone()), None);
        }
        let source = |c: &(String, String)| had.iter().find(|h| *h == c).or_else(|| had.iter().find(|h| h.1 == c.1 && !now.contains(h))).cloned();
        let from: Vec<Option<(String, String)>> = now.iter().map(source).collect();
        // two names for one meaning, or a key that the table is sorted by: make it again
        if from.iter().any(Option::is_none) || (!self.d.about().renames_keys && now.iter().zip(&from).any(|(c, f)| key.contains(&c.0) && f.as_ref().is_some_and(|f| f.0 != c.0))) {
            return (Some(had.clone()), None);
        }
        let used: Vec<&String> = from.iter().flatten().map(|f| &f.0).collect();
        let drop: Vec<String> = had.iter().filter(|h| !used.contains(&&h.0)).map(|h| h.0.clone()).collect();
        let between = |c: &String| ours(&format!("was_{c}"), had.iter().chain(now).map(|c| &c.0));
        let rename: Vec<[String; 3]> = now.iter().zip(from.iter().flatten()).filter(|(c, f)| c.0 != f.0).map(|(c, f)| [f.0.clone(), between(&f.0), c.0.clone()]).collect();
        let moves = !drop.is_empty() || !rename.is_empty();
        (Some(now.to_vec()), moves.then(|| Act::Reshape { table: table.to_string(), drop, rename }))
    }
}

/// What is written, and how much of it there was to do.
/// The word under which a view keeps the fingerprint of its text.
const VIEW: &str = "(view)";
/// An object of the engine the one of the text that made it.
const OBJECT: &str = "(object)";
/// And a table the one of how it is stored.
const STORED: &str = "(stored)";

fn made_of(cols: &[(String, String)], stored: &Option<Kept>) -> String {
    pairs(&cols.iter().cloned().chain(stored.iter().map(|k| (STORED.to_string(), k.print.clone()))).collect::<Vec<_>>())
}

fn pairs(cols: &[(String, String)]) -> String {
    cols.iter().map(|(n, p)| format!("{}={p}", n.replace('%', "%25").replace(',', "%2C").replace('=', "%3D"))).collect::<Vec<_>>().join(",")
}

/// What stopped a run, or would have: a rule about numbers with its worst groups, a month that was over and moves.
pub fn held(g: &Gen, rows: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut last = Value::Null;
    let text = |v: &Value| match v {
        Value::String(s) => s.trim_end_matches(" 00:00:00").to_string(),
        Value::Null => "nothing".into(),
        v => v.to_string(),
    };
    for r in rows.iter().filter(|r| r.get("many__").is_some() && r.get(HELD).is_some()) {
        let many = r["many__"].as_u64().unwrap_or(1);
        let new = last != r[HELD];
        last = r[HELD].clone();
        let line = if let Some(c) = r[HELD].as_u64().and_then(|i| g.p.claims.get(i as usize)) {
            if new {
                let within = c.within.as_ref().map(|(n, p)| format!(" within {n}{}", if *p { " %" } else { "" })).unwrap_or_default();
                let said = c.words.as_ref().map(|w| format!("{w}: ")).unwrap_or_default();
                out.push(format!("{said}`{}{within}` does not hold for {many} group{}", c.text(), if many == 1 { "" } else { "s" }));
            }
            let place: Vec<String> = r.as_object().into_iter().flatten().filter(|(k, _)| !k.ends_with("__")).map(|(k, v)| format!("{k} {}", text(v))).collect();
            let side = |i: usize| c.text().split(&format!(" {} ", c.op)).nth(i).unwrap_or_default().split(" by ").next().unwrap_or_default().to_string();
            format!("{}{}: {}, {}: {}", place.join(", "), if place.is_empty() { "" } else { ": " }.to_string() + &side(0), text(&r["left__"]), side(1), text(&r["right__"]))
        } else {
            if new {
                out.push(format!("{} moves in a {} that was over", text(&r[HELD]), text(&r["span__"])));
            }
            let (was, is) = (r["was__"].as_f64().unwrap_or(0.0), r["is__"].as_f64().unwrap_or(0.0));
            let share = if was == 0.0 { String::new() } else { format!(" ({:+.1} %)", (is - was) / was.abs() * 100.0) };
            format!("{} from {}: {was} becomes {is}{share}", text(&r["number__"]), text(&r["since__"]))
        };
        let all = out.last_mut().expect("just pushed");
        all.push_str(&format!("\n    {line}"));
        if all.matches("\n    ").count() == 3 && many > 3 {
            all.push_str(&format!("\n    and {} more", many - 3));
        }
    }
    out
}

/// `note: 12 orders wait for their rate for more than 3 days, the first since 2026-03-01`
pub fn late_words(r: &Value) -> String {
    let (n, thing) = (r["many__"].as_u64().unwrap_or(0), r["late__"].as_str().unwrap_or_default());
    let s = if n == 1 { "" } else { "s" };
    let days = r["days__"].as_u64().unwrap_or(0);
    format!("note: {n} {thing}{s} wait{} for {} {} longer than {days} day{}, the first since {}", if n == 1 { "s" } else { "" }, if n == 1 { "its" } else { "their" }, r["for__"].as_str().unwrap_or_default(), if days == 1 { "" } else { "s" }, r["since__"].as_str().unwrap_or_default().trim_end_matches(" 00:00:00"))
}
