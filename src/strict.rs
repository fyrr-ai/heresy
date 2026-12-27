//! Where a mistake would be silent, a program has to say more. Every rule here stands for a way in which wrong numbers were published and nothing stopped.
//! A rule only asks for facts that somebody knows; it never asks "are you sure".

use std::collections::BTreeSet;

use crate::ast::*;
use crate::check::{Checker, Found, Sum, columns, find, first_name, kept, way, without};
use crate::fault::Fault;
use crate::show::{canon, show};

fn names(v: &[String]) -> String {
    v.iter().map(|v| format!("'{v}'")).collect::<Vec<_>>().join(", ")
}

/// A number, a day or true: something that a reader takes for measured.
fn constant(x: &X) -> bool {
    match &x.e {
        E::Num(_) | E::Date(_) | E::Bool(_) => true,
        E::Neg(a) => constant(a),
        _ => false,
    }
}

impl<'a> Checker<'a> {
    /// What the rules about silence say, after `all`.
    pub fn strict(&mut self) -> Vec<Fault> {
        let mut out = vec![];
        let torn = std::mem::take(&mut self.torn);
        for (i, (name, gap, f)) in torn.iter().enumerate() {
            // where a part of this is torn already, that place is enough
            let inside = |s: crate::lex::Span| s != f.span && s.file == f.span.file && s.start >= f.span.start && s.end <= f.span.end;
            if !torn.iter().enumerate().any(|(j, (n, g, k))| i != j && n == name && g == gap && inside(k.span))
                && let Some(e) = self.p.entity(name)
                && !self.counted_have(e).contains(gap)
            {
                out.push(f.clone());
            }
        }
        let own = self.p.entities.iter().filter_map(|e| if let From::Sql { columns, .. } = &e.from { Some(columns) } else { None });
        for c in self.p.sources.iter().map(|s| &s.columns).chain(own).flatten() {
            self.described(c, &mut out);
        }
        // the things whose rows somebody counts or adds up
        let mut counted: BTreeSet<String> = self.p.measures.iter().map(|m| m.entity.clone()).collect();
        for e in &self.p.entities {
            match &e.from {
                From::Source { only: Some(x), .. } => self.left_out(x, e, &mut out),
                From::Pair { only, .. } => self.look(only, Some(e), &mut counted, &mut out),
                _ => (),
            }
            for l in &e.links {
                l.on.iter().chain(&l.as_of).for_each(|x| self.look(x, Some(e), &mut counted, &mut out));
                self.partner(l, e, &mut out);
            }
            for a in &e.attrs {
                nothing(&a.expr, &a.name, &mut out);
            }
            for x in e.attrs.iter().map(|a| &a.expr).chain(&e.counts).chain(e.requires.iter().map(|r| &r.0)) {
                self.look(x, Some(e), &mut counted, &mut out);
                self.always(x, Some(e), &mut out);
            }
        }
        for m in &self.p.measures {
            nothing(&m.expr, &m.name, &mut out);
            self.look(&m.expr, self.p.entity(&m.entity), &mut counted, &mut out);
            self.always(&m.expr, self.p.entity(&m.entity), &mut out);
        }
        for c in &self.p.claims {
            for x in c.question.items.iter().map(|i| &i.expr).chain(&c.question.having) {
                self.always(x, None, &mut out);
            }
        }
        for q in self.p.outputs.iter().map(|o| &o.question) {
            let homes = self.all_homes(q);
            counted.extend(homes.iter().cloned());
            let root = self.root(q).ok().flatten();
            let one = if q.each.is_some() { root } else { None };
            for x in q.items.iter().map(|i| &i.expr).chain(&q.having) {
                self.look(x, one, &mut counted, &mut out);
                self.always(x, one, &mut out);
            }
            for i in &q.items {
                let name = i.name.clone().unwrap_or_default();
                nothing(&i.expr, &name, &mut out);
                if let Some(e) = one {
                    self.another(&i.expr, &name, e, &mut out);
                }
            }
            if let ([home], None) = (&homes[..], one)
                && let Some(e) = self.p.entity(home)
            {
                for d in &q.by {
                    self.another(&d.expr, d.name.as_deref().unwrap_or_default(), e, &mut out);
                }
            }
            for home in homes.iter().filter_map(|h| self.p.entity(h)).chain(root.filter(|_| q.each.is_some())) {
                for x in q.by.iter().map(|d| &d.expr).chain(&q.only) {
                    if let Ok(x) = self.place(x, home, root) {
                        self.look(kept(x), Some(home), &mut counted, &mut out);
                    }
                }
            }
        }
        for e in self.p.entities.iter().filter(|e| counted.contains(&e.name)) {
            self.placed(e, &mut out);
        }
        if !self.p.unsaid {
            out.extend(self.decided());
        }
        let mut seen = BTreeSet::new();
        out.retain(|f| seen.insert((f.span, f.title.clone())));
        out
    }

    fn described(&self, c: &Column, out: &mut Vec<Fault>) {
        if c.optional && c.means.is_none() {
            let zero = match c.ty.as_str() {
                "int" | "decimal" | "float" => "means 0",
                "text" => "means 'none'",
                "bool" => "means false",
                _ => "means 2000-01-01",
            };
            out.push(
                Fault::new(c.span, format!("what does it mean that `{}` is missing?", c.name))
                    .rule("missing")
                    .why("a sum leaves such a row out, a condition fails for it, and nobody is told")
                    .fix(format!("it is read as a value: `{} {zero}`", if c.blank { "or ''" } else { "or null" }))
                    .fix("it exists and has not come yet: `means unknown`: numbers wait for it, and say so")
                    .fix("there is no such thing: `means none`: whoever uses it has to ask `is not null`"),
            );
        }
        if let (Some(all), Role::Plain) = (&c.values, c.role) {
            out.push(
                Fault::new(c.span, format!("is `{}` a state or a kind?", c.name))
                    .rule("state")
                    .fix(format!("something that a thing goes through (paid, sent back): `{} state in ({})`: every rule places all of its values", c.name, names(all)))
                    .fix(format!("a sort of things (web, desk): `{} kind in ({})`: a rule may name some of them", c.name, names(all))),
            );
        }
        if c.role == Role::State && c.open {
            out.push(Fault::new(c.span, "a state has no `or other`: every rule has to place all of its values").rule("state").fix("a new value stops the run until somebody says what it is"));
        }
    }

    fn partner(&self, l: &Link, e: &'a Entity, out: &mut Vec<Fault>) {
        // `id` = `id`: two things that number themselves meet by chance. And where an `order_id` stands beside the `id` that would be taken, it is the one
        if let Some(to) = self.p.entity(&l.to).filter(|to| l.on.is_empty() && to.name != e.name && !matches!(e.from, From::Pair { .. })) {
            let cols = columns(self.p, e);
            let of_it = |n: &str| [&to.name, &l.name].iter().any(|t| n.to_lowercase().contains(&t.to_lowercase()));
            let other = |k: &str| cols.iter().map(|c| c.name.as_str()).find(|c| *c != k && !of_it(k) && of_it(c) && c.to_lowercase().ends_with(&k.to_lowercase()));
            let way = if l.whole { "part of" } else { "->" };
            let shared = format!("they really share it: `{way} {}({})`", to.name, to.key.join(", "));
            let f = |title: String| Fault::new(l.span, title).rule("one-partner");
            if let [k] = &e.key[..]
                && to.key == e.key
                && !of_it(k)
            {
                let f = f(format!("the `{k}` of a {} is its own: is it the `{k}` of its {} too?", e.name, to.name)).why("a partner is found by columns of the same name, and here both only number themselves");
                let named = cols.iter().find(|c| c.name != *k && of_it(&c.name));
                let f = if let Some(c) = named { f.fix(format!("`{way} {}({})`", to.name, c.name)) } else { f };
                out.push(f.fix(shared));
            } else if let Some((k, c)) = to.key.iter().find_map(|k| Some((k, other(k)?))) {
                let right: Vec<&str> = to.key.iter().map(|k| other(k).unwrap_or(k)).collect();
                let f = f(format!("each `{}` has both `{k}` and `{c}`: which of them is the `{k}` of its {}?", e.name, to.name)).why(format!("a partner is found by columns of the same name, and that is `{k}`"));
                out.push(f.fix(format!("`{way} {}({})`", to.name, right.join(", "))).fix(shared));
            }
        }
        if l.absent == Absent::Skip {
            out.push(
                Fault::new(l.span, format!("rows without their `{}` would be gone, and nobody would see it", l.name))
                    .rule("missing")
                    .fix("it has not come yet: `or wait`: numbers say how many wait")
                    .fix(format!("there is none: `or missing`, and `counts when {}.{} is not null`", l.name, self.p.entity(&l.to).and_then(|e| e.key.first().cloned()).unwrap_or_default())),
            );
        }
        if l.as_of.is_some() && l.oldest.is_none() {
            out.push(
                Fault::new(l.span, format!("how old may a `{}` be?", l.to))
                    .rule("as-of")
                    .why("when no new one arrives, the last one goes on for ever and every number looks complete")
                    .fix("the longest usual pause, a weekend for example: `as of day up to 3 days`: an older one is not there")
                    .fix("it holds until the next one: `as of day however old`"),
            );
        }
    }

    /// `where` behind a source: rows that no `require` will ever see.
    fn left_out(&mut self, x: &'a X, e: &'a Entity, out: &mut Vec<Fault>) {
        match &x.e {
            E::Bin("and" | "or", a, b) => {
                self.left_out(a, e, out);
                self.left_out(b, e, out);
            }
            E::Not(a) => self.left_out(a, e, out),
            E::IsNull(_, true) => (),
            _ => {
                // a sort of rows, or a time from which on they are looked at
                let mut all = vec![];
                crate::sql::paths_of(x, &mut all);
                let about: Vec<Option<Column>> = all.into_iter().filter(|p| p != &["now"]).map(|p| self.behind(&X { e: E::Path(p), span: x.span }, e).map(|b| b.1)).collect();
                if about.is_empty() || !about.iter().all(|c| c.as_ref().is_some_and(|c| c.role == Role::Kind || matches!(c.ty.as_str(), "bool" | "date" | "time"))) {
                    out.push(
                        Fault::new(x.span, format!("rows where `{}` does not hold are gone here before anything looks at them", show(x)))
                            .rule("where")
                            .why("no `require` sees them, and no number says that they are missing")
                            .fix("what does not count: `counts when ...` inside of the braces")
                            .fix("another sort of rows in the same table: describe the column as a `kind in (...)`"),
                    );
                }
            }
        }
    }

    /// The column behind a name, through partners, plain names and parts of a whole.
    pub fn behind(&self, x: &X, e: &'a Entity) -> Option<(&'a Entity, Column)> {
        let E::Path(path) = &x.e else { return None };
        let (mut at, mut path) = (e, &path[..]);
        if path.len() > 1 && way(self.p, e, path).is_none() {
            (at, path) = (self.p.entity(&path[0])?, &path[1..]);
        }
        for i in 0..path.len() {
            match way(self.p, at, &path[i..])? {
                Found::Link(l) => at = self.p.entity(&l.to)?,
                Found::Column(c) if i + 1 == path.len() => return Some((at, c.clone())),
                Found::Attr(a) if i + 1 == path.len() => return self.behind(&a.expr, at),
                _ => return None,
            }
        }
        None
    }

    /// Of a thing that is counted, the state says which rows count.
    fn placed(&self, e: &'a Entity, out: &mut Vec<Fault>) {
        fn asks(c: &Checker, x: &X, e: &Entity, name: &str) -> bool {
            matches!(&x.e, E::Path(p) if p.len() == 1) && c.behind(x, c.p.entity(&e.name).expect("its own")).is_some_and(|(at, k)| at.name == e.name && k.name == name)
                || x.parts().into_iter().any(|p| asks(c, p, e, name))
        }
        for c in columns(self.p, e).into_iter().filter(|c| c.role == Role::State) {
            if !e.counts.as_ref().is_some_and(|x| asks(self, x, e, &c.name)) {
                let all = c.values.clone().unwrap_or_default();
                out.push(
                    Fault::new(e.span, format!("which `{}` count? `{}` goes through {}", e.name, c.name, names(&all)))
                        .rule("state")
                        .why("numbers of this thing would add them all up, what was called off as well, and nobody has said that this is meant")
                        .fix(format!("place every value: `counts when {} in ({}) not (...)`", c.name, names(&all[..1.min(all.len())])))
                        .fix(format!("if all of them count: `counts when {} in ({})`", c.name, names(&all))),
                );
            }
        }
    }

    /// `status in ('paid') not ('void')`: with every value on one of the two sides.
    fn compared(&self, x: &X, e: &'a Entity, with: &[&X], rest: &[String], no: bool, span: crate::lex::Span, out: &mut Vec<Fault>) {
        let said: Vec<String> = with.iter().filter_map(|w| if let E::Text(t) = &w.e { Some(t.clone()) } else { None }).collect();
        if said.is_empty() {
            return;
        }
        let Some((_, c)) = self.behind(x, e) else { return };
        let what = show(x);
        match (c.role, &c.values) {
            (Role::Plain, None) if c.ty == "text" && said.iter().any(|t| !t.is_empty()) => out.push(
                Fault::new(span, format!("`{what}` is any text: nobody would notice if {} were written in another way", names(&said[..1])))
                    .rule("closed-list")
                    .fix(format!("describe what it can be: `{} kind in ({}, ...)`; or, if new values come and go, `... or other`", c.name, names(&said))),
            ),
            (Role::State, Some(all)) => {
                let left: Vec<String> = all.iter().filter(|v| !said.contains(v) && !rest.contains(v)).cloned().collect();
                if no || !left.is_empty() {
                    let (yes, no_) = if no { (left.clone(), said.clone()) } else { (said.clone(), rest.iter().cloned().chain(left.clone()).collect()) };
                    out.push(
                        Fault::new(span, if no { format!("this counts {} without saying so", names(&left)) } else { format!("and {}? This rule about `{what}` does not say", names(&left)) })
                            .rule("state")
                            .why("the next state that somebody invents falls on one of the two sides, and nobody has decided on which")
                            .fix(format!("place every value: `{what} in ({}) not ({})`, if that is what is meant", names(&yes), names(&no_))),
                    );
                }
            }
            _ => (),
        }
    }

    /// What shows one column under the name of another one.
    fn another(&self, x: &X, name: &str, e: &'a Entity, out: &mut Vec<Fault>) {
        let mut paths = vec![];
        crate::sql::paths_of(x, &mut paths);
        let mut meant = x.clone();
        self.unfold(&mut meant, Some(e), 0);
        crate::sql::paths_of(&meant, &mut paths);
        // `rate.currency as currency`: the partner was found by it
        let found_by = |p: &Vec<String>| {
            let Some(l) = p.first().filter(|_| p.len() == 2 && p[1] == name).and_then(|l| e.link(l)) else { return false };
            self.p.entity(&l.to).is_some_and(|t| t.key.contains(&p[1]))
        };
        if name.is_empty() || paths.is_empty() || !columns(self.p, e).iter().any(|c| c.name == name) || paths.iter().any(|p| p == &[name] || p == &[e.name.as_str(), name] || found_by(p)) {
            return;
        }
        out.push(
            Fault::new(x.span, format!("every `{}` has a `{name}` of its own, and this shows `{}` under that name", e.name, show(x)))
                .rule("one-definition")
                .why("a name means one thing; whoever reads the table takes one for the other")
                .fix(format!("show the column itself: `{name}`"))
                .fix("or give this one a name of its own"),
        );
    }

    /// The names of a thing replaced by what they stand for.
    fn unfold(&self, x: &mut X, e: Option<&'a Entity>, depth: u8) {
        if let E::Path(p) = &x.e
            && p.len() == 1
            && depth < 6
        {
            match e.and_then(|e| find(self.p, e, &p[0])) {
                Some(Found::Attr(a)) => {
                    let mut y = a.expr.clone();
                    self.unfold(&mut y, e, depth + 1);
                    *x = y;
                }
                Some(_) => (),
                None => {
                    if let Some(m) = self.p.measure(&p[0]) {
                        let mut y = m.expr.clone();
                        self.unfold(&mut y, self.p.entity(&m.entity), depth + 1);
                        // numbers of two things are two numbers, even if they are written alike
                        x.e = E::Path(vec![m.entity.clone(), canon(&y)]);
                    }
                }
            }
            return;
        }
        x.parts_mut().into_iter().for_each(|p| self.unfold(p, e, depth));
    }

    pub fn meant(&self, x: &X, e: Option<&'a Entity>) -> String {
        let mut y = x.clone();
        self.unfold(&mut y, e, 0);
        canon(&y)
    }

    /// The least that this can be, where that is known: a count is 0 or more.
    fn least(&self, x: &X, e: Option<&'a Entity>, depth: u8) -> Option<i64> {
        if depth > 6 {
            return None;
        }
        let of = |x: &X| self.least(x, e, depth + 1);
        match &x.e {
            E::Num(n) => n.parse().ok(),
            E::Neg(a) => match &a.e {
                E::Num(n) => n.parse::<i64>().ok().map(|n| -n),
                _ => None,
            },
            E::Path(p) if p.len() == 1 => match e.and_then(|e| find(self.p, e, &p[0])) {
                Some(Found::Attr(a)) => of(&a.expr),
                Some(_) => None,
                None => self.p.measure(&p[0]).and_then(|m| self.least(&m.expr, self.p.entity(&m.entity), depth + 1)),
            },
            E::Else(a, b) => Some(of(a)?.min(of(b)?)),
            E::Case(whens, other) => whens.iter().map(|w| &w.1).chain(other.as_deref()).map(of).collect::<Option<Vec<_>>>()?.into_iter().min(),
            E::Bin("+", a, b) => of(a)?.checked_add(of(b)?),
            E::Call(c) => match c.name.as_str() {
                "count" | "length" | "abs" => Some(0),
                "rank" | "row" => Some(1),
                "sum" => of(c.args.first()?).filter(|n| *n >= 0).map(|_| 0),
                _ => None,
            },
            _ => None,
        }
    }

    /// An expression that has one possible value: the other half of it was meant to be something else.
    fn always(&self, x: &X, e: Option<&'a Entity>, out: &mut Vec<Fault>) {
        let mut say = |title: String, why: &str, fix: String| out.push(Fault::new(x.span, title).rule("always").why(why.to_string()).fix(fix));
        let twice = "what is written twice was meant to be two different things";
        match &x.e {
            E::Bin(op @ ("and" | "or"), a, b) => {
                let mut all = vec![];
                each_of(a, op, &mut all);
                let right: Vec<String> = { let mut v = vec![]; each_of(b, op, &mut v); v.into_iter().map(canon).collect() };
                if let Some(y) = all.into_iter().find(|y| right.contains(&canon(y))) {
                    say(format!("`{}` is asked twice", show(y)), twice, "ask for the other one, or once".into());
                }
            }
            E::Bin(op @ ("/" | "-" | "%" | "=" | "!=" | "<" | ">" | "<=" | ">="), a, b) if self.meant(a, e) == self.meant(b, e) => {
                let gives = match *op {
                    "/" => "always 1",
                    "-" | "%" => "always 0",
                    "=" | "<=" | ">=" => "always true",
                    _ => "never true",
                };
                let same = if canon(a) == canon(b) { String::new() } else { format!(": `{}` and `{}` are the same", show(a), show(b)) };
                say(format!("this is {gives}{same}"), twice, "name the other one".into());
            }
            E::Bin(op @ ("=" | "!=" | "<" | ">" | "<=" | ">="), a, b) => {
                let turned = |op: &'static str| match op { "<" => ">", ">" => "<", "<=" => ">=", ">=" => "<=", o => o };
                for (a, op, b) in [(a, *op, b), (b, turned(op), a)] {
                    let number = |x: &X| crate::sql::bare_number(x).and_then(|n| n.parse::<i64>().ok());
                    if number(a).is_some() {
                        continue;
                    }
                    let (Some(k), Some(n)) = (number(b), self.least(a, e, 0)) else { continue };
                    let holds = match op {
                        "<" if n >= k => false,
                        "<=" | "=" if n > k => false,
                        ">=" if n >= k => true,
                        ">" | "!=" if n > k => true,
                        _ => continue,
                    };
                    let less = if n == 0 { "none: `... = 0`; some: `... > 0`".to_string() } else { format!("it starts with {n}") };
                    say(format!("this is {} true: `{}` is {n} or more", if holds { "always" } else { "never" }, show(a)), "a condition that cannot decide anything was meant to ask for something else", less);
                }
            }
            E::Case(whens, Some(other)) if whens.iter().all(|w| canon(&w.1) == canon(other)) => {
                say(format!("every branch gives `{}`", show(other)), "the conditions decide nothing", "say what the other branches give, or leave the `case` out".into());
            }
            E::Call(c) if matches!(c.name.as_str(), "greatest" | "least") && c.args.len() > 1 && c.args.iter().all(|a| canon(a) == canon(&c.args[0])) => {
                say(format!("`{}` of one thing", c.name), twice, "name the other one".into());
            }
            E::Call(c) => {
                if let (Some((per, _)), Some(e)) = (&c.per, e) {
                    let names: Vec<String> = per.iter().flat_map(|p| self.key_in(p, e)).collect();
                    if !e.key.is_empty() && e.key.iter().all(|k| names.contains(k)) {
                        say(format!("one `{}` is one {}: every group has one row", e.name, e.key.join(", ")), "over one row a sum is the value itself, a rank is 1, and there is no next one", "name what the rows share: a part of the key, a partner, a day".into());
                    } else if (c.distinct || matches!(c.name.as_str(), "min" | "max" | "avg" | "first" | "last"))
                        && let Some(a) = c.args.first().filter(|a| per.iter().any(|p| canon(p) == canon(a)))
                    {
                        say(format!("all rows of a group have the same `{}`", show(a)), "the rows were put together by it", "name another value, or other groups".into());
                    }
                }
                // `sum(line.price)` inside of an order speaks of lines
                if let Some(child) = first_name(x).filter(|_| c.gathers()).and_then(|n| self.p.entity(&n)).filter(|k| e.is_none_or(|e| k.name != e.name && way(self.p, e, &[k.name.clone()]).is_none())) {
                    x.parts().into_iter().for_each(|p| self.always(&without(p, &child.name), Some(child), out));
                    return;
                }
            }
            _ => (),
        }
        x.parts().into_iter().for_each(|p| self.always(p, e, out));
    }

    fn look(&mut self, x: &'a X, e: Option<&'a Entity>, counted: &mut BTreeSet<String>, out: &mut Vec<Fault>) {
        let at = |c: &Self, x: &X| e.or_else(|| first_name(x).and_then(|n| c.p.entity(&n)));
        match &x.e {
            E::Bin("=" | "!=" | "<>", a, b) => {
                for (a, b) in [(a, b), (b, a)] {
                    if let (Some(e), E::Text(_)) = (at(self, a), &b.e) {
                        self.compared(a, e, &[&**b], &[], !matches!(&x.e, E::Bin("=", ..)), x.span, out);
                    }
                }
            }
            E::In(a, list, no, rest) => {
                if let Some(e) = at(self, a) {
                    self.compared(a, e, &list.iter().collect::<Vec<_>>(), rest, *no, x.span, out);
                }
            }
            E::Case(whens, other) => {
                if let Some(e) = at(self, x)
                    && self.one_state(whens, other.as_deref(), e, x, out)
                {
                    for v in whens.iter().map(|w| &w.1).chain(other.as_deref()) {
                        self.look(v, Some(e), counted, out);
                    }
                    return;
                }
                let gone = |c: &X, no: bool| matches!(&c.e, E::IsNull(_, n) if *n == no);
                for (i, (c, v)) in whens.iter().enumerate() {
                    let next = whens.get(i + 1).map(|w| &w.1).or(other.as_deref());
                    let bad = if gone(c, false) { Some(v) } else if gone(c, true) { next } else { None };
                    if let (Some(v), E::IsNull(a, _)) = (bad.filter(|v| constant(v)), &c.e) {
                        out.push(made_up(v, &show(a)));
                    }
                }
            }
            E::Else(a, b) if constant(b) => {
                let zero = matches!(&b.e, E::Num(n) if n.parse() == Ok(0.0));
                let info = match e {
                    Some(e) => self.value(a, e),
                    None => self.number(a, None),
                };
                // what adds up and is not there is nothing: a day without bookings has 0 of them
                if !(zero && info.is_ok_and(|i| matches!(i.sum, Sum::Flow(_)) && !self.own_gap(a, e))) {
                    out.push(made_up(b, &show(a)));
                }
            }
            E::Call(c) if c.gathers() => {
                // `sum(line.price)` inside of an order speaks of lines
                if let Some(child) = first_name(x).and_then(|n| self.p.entity(&n)).filter(|k| e.is_none_or(|e| k.name != e.name && way(self.p, e, &[k.name.clone()]).is_none())) {
                    counted.insert(child.name.clone());
                    for p in x.parts() {
                        self.look(kept(without(p, &child.name)), Some(child), counted, out);
                    }
                    return;
                }
            }
            _ => (),
        }
        for p in x.parts() {
            self.look(p, e, counted, out);
        }
    }

    /// Is it a column of the thing itself that may be missing? What that means is said where the column is described.
    fn own_gap(&self, x: &X, e: Option<&'a Entity>) -> bool {
        e.and_then(|e| self.behind(x, e).map(|(at, c)| at.name == e.name && c.optional)).unwrap_or(false)
    }

    /// A `case` that asks one state only has a branch for every value, and no `else` that takes the next one in silence.
    fn one_state(&self, whens: &[(X, X)], other: Option<&X>, e: &'a Entity, x: &X, out: &mut Vec<Fault>) -> bool {
        let mut about: Option<(String, Vec<String>)> = None;
        let mut said = vec![];
        for (c, _) in whens {
            let (a, list): (&X, Vec<&X>) = match &c.e {
                E::Bin("=", a, b) if matches!(b.e, E::Text(_)) => (a, vec![b]),
                E::In(a, list, false, _) => (a, list.iter().collect()),
                _ => return false,
            };
            let Some((_, Column { role: Role::State, values: Some(all), .. })) = self.behind(a, e) else { return false };
            if about.as_ref().is_some_and(|(n, _)| *n != canon(a)) {
                return false;
            }
            about = Some((canon(a), all));
            said.extend(list.into_iter().filter_map(|w| if let E::Text(t) = &w.e { Some(t.clone()) } else { None }));
        }
        let Some((name, all)) = about else { return false };
        let left: Vec<String> = all.into_iter().filter(|v| !said.contains(v)).collect();
        if !left.is_empty() || other.is_some() {
            out.push(
                Fault::new(other.map_or(x.span, |o| o.span), if left.is_empty() { format!("every value of `{name}` has a branch: `else` waits for the next one, in silence") } else { format!("and {}? This rule about `{name}` does not say", names(&left)) })
                    .rule("state")
                    .fix(if left.is_empty() { "leave `else` out".to_string() } else { format!("a branch for each: `when {name} in ({}) then ...`, and no `else`", names(&left)) }),
            );
        }
        true
    }
}

fn each_of<'x>(x: &'x X, op: &str, out: &mut Vec<&'x X>) {
    match &x.e {
        E::Bin(o, a, b) if *o == op => {
            each_of(a, op, out);
            each_of(b, op, out);
        }
        _ => out.push(x),
    }
}

/// A column of nothing.
fn nothing(x: &X, name: &str, out: &mut Vec<Fault>) {
    if matches!(x.e, E::Null) {
        let name = if name.is_empty() { "this".to_string() } else { format!("`{name}`") };
        out.push(
            Fault::new(x.span, format!("{name} is always empty"))
                .rule("always")
                .why("whoever reads it takes it for something that has not come yet")
                .fix("say where it comes from")
                .fix("or leave it out until somebody knows"),
        );
    }
}

fn made_up(x: &X, what: &str) -> Fault {
    Fault::new(x.span, format!("nobody has measured this {}", show(x)))
        .rule("made-up")
        .why(format!("where `{what}` is missing, a number that somebody made up is added to those that are true, and it looks like them"))
        .fix("it has not come yet: `or wait` where the partner is named, or `or null means unknown` where the column is described: numbers say how many wait")
        .fix("missing means this value, always: say it where the column is described: `or null means 0`")
}
