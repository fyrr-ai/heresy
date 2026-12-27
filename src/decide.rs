//! What no row and no proof can say: the places where a program decides something that only a person knows. The compiler does not
//! know the rule, but it knows the place, and it lets nobody past it without a sentence. Whoever writes the sentence has to think of
//! the other reading, and whoever approves the change reads it.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::check::{Checker, Found, columns, way};
use crate::fault::{Fault, Files};
use crate::lex::Span;
use crate::native::{name_parts, whole_name};
use crate::sentences::{Sentence, sentences};
use crate::show::show;

/// Words with which the name of a column says that some rows are not like the others.
pub const MARKS: [&str; 36] = [
    "deleted", "delete", "removed", "void", "voided", "cancelled", "canceled", "internal", "archived", "draft", "invalid", "valid", "active", "inactive", "disabled", "duplicate", "reversed", "refunded", "revoked", "hidden", "spam", "bot", "sandbox", "demo",
    "fake", "dummy", "excluded", "expired", "suspended", "rejected", "superseded", "current", "latest", "obsolete", "withdrawn", "terminated",
];
/// The same where they stand at the end.
pub const SORTS: [&str; 12] = ["status", "state", "stage", "type", "kind", "class", "classification", "flag", "test", "required", "mode", "phase"];

fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut low = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            out.push(String::new());
            low = false;
            continue;
        }
        if out.is_empty() || c.is_uppercase() && low {
            out.push(String::new());
        }
        low = c.is_lowercase() || c.is_numeric();
        out.last_mut().expect("just made").extend(c.to_lowercase());
    }
    out.retain(|w| !w.is_empty());
    out
}

/// `is_test`, `_deleted`, `accountType`: whoever leaves such a column alone should say why.
pub fn marks(name: &str) -> bool {
    let w = words(name);
    w.len() > 1 && matches!(w[0].as_str(), "is" | "has") || w.iter().any(|x| MARKS.contains(&x.as_str())) || w.last().is_some_and(|x| SORTS.contains(&x.as_str()))
}

/// Does a reason speak of this column? `active` of `inactive accounts are shown too`.
fn speaks_of(reason: &str, name: &str) -> bool {
    let r = reason.to_lowercase();
    let w = words(name);
    let marked: Vec<&String> = w.iter().filter(|x| MARKS.contains(&x.as_str()) || SORTS.contains(&x.as_str())).collect();
    let few = |x: &str| x.chars().take(5).collect::<String>();
    r.contains(&name.to_lowercase()) || if marked.is_empty() { w.iter().any(|x| x.len() > 3 && r.contains(&few(x))) } else { marked.iter().any(|x| r.contains(&few(x))) }
}

/// Does a reason speak of this number? `72` of `up to 72 hours before`.
fn speaks_of_number(reason: &str, n: &str) -> bool {
    const SMALL: [&str; 11] = ["two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let word = n.parse::<usize>().ok().and_then(|n| SMALL.get(n.wrapping_sub(2)));
    // 100.0 is 100, and `72h` is 72
    let same = |w: &str| w.trim_end_matches(|c: char| c == '.' || c.is_ascii_alphabetic()).parse::<f64>().is_ok_and(|w| n.parse::<f64>() == Ok(w));
    n.contains('-') && reason.contains(n) || reason.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).any(|w| same(w) || word.is_some_and(|x| w == *x))
}

fn known(s: &Source, column: &str) -> bool {
    s.columns.iter().any(|c| c.name.eq_ignore_ascii_case(column)) || s.ignores.iter().any(|i| i.0.eq_ignore_ascii_case(column))
}

fn quoted(v: &[String]) -> String {
    v.iter().map(|t| if t == OTHER { "other".to_string() } else { format!("'{t}'") }).collect::<Vec<_>>().join(", ")
}

/// `count() where ...`
pub fn filters<'x>(x: &'x X, out: &mut Vec<&'x X>) {
    if let E::Call(c) = &x.e
        && let Some(f) = &c.filter
    {
        out.push(f);
    }
    x.parts().into_iter().for_each(|p| filters(p, out));
}

/// A number or a day that somebody wrote down.
fn by_hand(x: &X) -> Option<String> {
    match &x.e {
        E::Num(n) => Some(n.clone()),
        E::Neg(a) => by_hand(a).map(|n| format!("-{n}")),
        E::Date(d) => Some(d.clone()),
        _ => None,
    }
}

fn one_of(n: &str, all: &[f64]) -> bool {
    n.parse::<f64>().is_ok_and(|n| all.contains(&n.abs()))
}

fn of_week(x: &X) -> bool {
    matches!(&x.e, E::Call(c) if c.name == "weekday")
}

/// The numbers, days, patterns and orders that somebody chose, with the question about each.
fn chosen(x: &X, out: &mut Vec<(Span, String)>) {
    let mut ask = |s: Span, q: String| out.push((s, q));
    match &x.e {
        E::Bin("=" | "!=" | "<" | ">" | "<=" | ">=", a, b) => {
            for (v, other) in [(b, a), (a, b)] {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[0.0, 1.0]) && !of_week(other)) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        E::Bin("*" | "/" | "%", a, b) => {
            for v in [a, b] {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[1.0, 7.0, 10.0, 12.0, 24.0, 60.0, 100.0, 1000.0, 3600.0, 86400.0, 1e6, 1e9])) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        E::Bin("+" | "-", a, b) => {
            for v in [a, b] {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[0.0, 1.0])) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        E::Between(_, a, b) => {
            for v in [a, b] {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[0.0, 1.0])) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        E::In(a, list, ..) if !of_week(a) => {
            if let Some((v, n)) = list.iter().find_map(|v| by_hand(v).map(|n| (v, n))) {
                ask(v.span, format!("why {n}?"));
            }
        }
        E::Like(_, b, _) if matches!(b.e, E::Text(_)) => ask(b.span, format!("why {}?", show(b))),
        E::Else(a, b) if b.of_rows() => ask(x.span, format!("why does `{}` come before `{}`?", show(a), show(b))),
        E::Until(_, d, ..) => ask(x.span, format!("why does it change on {d}?")),
        E::Case(whens, other) => {
            for v in whens.iter().map(|w| &w.1).chain(other.as_deref()) {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[0.0, 1.0])) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        E::Call(c) if matches!(c.name.as_str(), "greatest" | "least") => {
            for v in &c.args {
                if let Some(n) = by_hand(v).filter(|n| !one_of(n, &[0.0])) {
                    ask(v.span, format!("why {n}?"));
                }
            }
        }
        _ => (),
    }
    x.parts().into_iter().for_each(|p| chosen(p, out));
}

/// What a program decides that no row could show to be wrong, with what its author says about it. `p`: as it was read.
pub fn decisions(p: &Program, files: &Files) -> Vec<Sentence> {
    let by_choice = |x: &X| {
        let mut v = vec![];
        chosen(x, &mut v);
        !v.is_empty()
    };
    let mut decides: BTreeSet<(String, String)> = BTreeSet::new();
    for s in &p.sources {
        let owner = format!("source {}", s.name);
        decides.extend(s.columns.iter().filter(|c| matches!(c.means, Some(Means::Value(_)))).map(|c| (owner.clone(), c.name.clone())));
        decides.extend(s.ignores.iter().map(|i| (owner.clone(), format!("ignores {}", i.0))));
    }
    for e in &p.entities {
        let owner = format!("each {}", e.name);
        decides.insert((owner.clone(), "(counts)".into()));
        if matches!(e.from, From::Source { only: Some(_), .. } | From::Pair { .. }) {
            decides.insert((owner.clone(), "(is)".into()));
        }
        decides.extend(e.attrs.iter().filter(|a| by_choice(&a.expr)).map(|a| (owner.clone(), a.name.clone())));
    }
    decides.extend(p.measures.iter().filter(|m| by_choice(&m.expr)).map(|m| (if m.entity.is_empty() { "all".to_string() } else { format!("each {}", m.entity) }, m.name.clone())));
    let asks = |q: &Question| q.items.iter().map(|i| &i.expr).chain(q.by.iter().map(|d| &d.expr)).chain(&q.only).chain(&q.having).any(by_choice);
    decides.extend(p.outputs.iter().filter(|o| asks(&o.question)).map(|o| ("outputs".to_string(), o.name.clone())));
    sentences(p, files).into_iter().filter(|s| !s.why.is_empty() || decides.contains(&(s.owner.clone(), s.name.clone()))).collect()
}

impl<'a> Checker<'a> {
    pub fn decided(&mut self) -> Vec<Fault> {
        let mut out = vec![];
        self.unasked(&mut out);
        self.twins(&mut out);
        for e in &self.p.entities {
            for x in e.rules.iter().chain(if let From::Source { only, .. } = &e.from { only.as_ref() } else { None }) {
                self.sorts(x, e, false, &mut out);
            }
            let own = self.p.measures.iter().filter(|m| m.said() && m.entity == e.name);
            for m in own {
                let mut only = vec![];
                filters(&m.expr, &mut only);
                only.into_iter().for_each(|x| self.sorts(x, e, true, &mut out));
            }
        }
        self.unexplained(&mut out);
        self.texts(&mut out);
        self.wholes(&mut out);
        out
    }

    /// A text of SQL is a wall. What the compiler cannot see behind it is asked in front of it: which tables it reads, and what it leaves out.
    fn texts(&self, out: &mut Vec<Fault>) {
        for e in &self.p.entities {
            let From::Sql { own, .. } = &e.from else { continue };
            for t in own.unknown.iter().filter(|t| t.contains('.')) {
                out.push(
                    Fault::new(e.span, format!("the text behind `{}` reads `{t}`, and nothing describes it", e.name))
                        .rule("text")
                        .why("a column of it may say that some rows are not like the others, and nobody would be asked about it")
                        .fix(format!("`source {t} {{ id int  ... }}`: the columns that the text uses, and `ignores ...` for what it leaves aside")),
                );
            }
            self.asked_inside(e, own, out);
            if self.p.reason(e.span).and_then(|r| r.because.as_ref()).is_none_or(|w| w.split_whitespace().count() < 3) {
                out.push(
                    Fault::new(e.span, format!("nobody can look into the text behind `{}`: which rows does it leave out, and what does it decide?", e.name))
                        .rule("why")
                        .why("no row can show that it is wrong; a person who reads the reason can")
                        .fix("behind its columns: `because '...'`, and the other reading that was turned down: `not '...'`"),
                );
            }
        }
    }

    /// The source whose column a text means with `p.drug_type`, or with `drug_type`.
    fn column_of(&self, own: &Own, aliases: &BTreeMap<String, BTreeSet<String>>, column: &str) -> Option<(&'a Source, String)> {
        let mut parts = name_parts(column);
        let name = parts.pop()?;
        let read: Vec<&'a Source> = own.sources().into_iter().filter_map(|s| self.p.source(s)).collect();
        let of = [whole_name(&parts), parts.last().cloned().unwrap_or_default()].iter().find_map(|k| aliases.get(&k.to_lowercase()).filter(|_| !k.is_empty())).cloned();
        if let Some(of) = &of {
            if of.contains("()") {
                return None;
            }
            if let (1, Some(s)) = (of.len(), read.iter().find(|s| of.contains(&s.name))) {
                return Some((s, name));
            }
        }
        // the rows of another step of the text: the column has the same name as where it comes from, or nobody can say
        let all: Vec<&'a Source> = read.into_iter().filter(|s| known(s, &name)).collect();
        if let [one] = all[..] { Some((one, name)) } else { None }
    }

    /// What can be seen inside of a text: columns that nobody describes, words that nobody has listed, numbers and second choices
    /// that its reason does not speak of.
    fn asked_inside(&self, e: &Entity, own: &Own, out: &mut Vec<Fault>) {
        let text = own.text();
        let x = crate::inside::read(&text, own.db());
        let aliases = x.aliases();
        for c in x.qualified() {
            if let Some((s, name)) = self.column_of(own, &aliases, &c).filter(|(s, n)| !known(s, n)) {
                out.push(
                    Fault::new(e.span, format!("the text behind `{}` asks for `{c}`, and `source {}` does not describe it", e.name, s.name))
                        .rule("text")
                        .why("whether it can be missing, and which values it has, is asked where it is described")
                        .fix(format!("at the source: `{name} text`, `{name} int or null means none`, ...")),
                );
            }
        }
        let mut words: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for a in x.words() {
            if let Some((s, name)) = self.column_of(own, &aliases, &a.column) {
                let v = words.entry((s.name.clone(), name)).or_default();
                if !v.contains(&a.word) {
                    v.push(a.word);
                }
            }
        }
        for ((source, name), words) in words {
            let s = self.p.source(&source).expect("just found");
            let first = words.iter().take(8).map(|w| format!("'{}'", w.replace('\'', "''"))).collect::<Vec<_>>().join(", ");
            let Some(c) = s.columns.iter().find(|c| c.name.eq_ignore_ascii_case(&name)) else {
                if let Some(i) = s.ignores.iter().find(|i| i.0.eq_ignore_ascii_case(&name)) {
                    out.push(Fault::new(i.1, format!("`{name}` is ignored here, and the text behind `{}` asks for it", e.name)).rule("unused").fix(format!("describe it: `{name} kind in ({first}) or other`")));
                }
                continue;
            };
            match &c.values {
                None if c.ty == "text" => out.push(
                    Fault::new(c.span, format!("the text behind `{}` asks whether `{name}` is {first}, and nobody has listed what else it can be", e.name))
                        .rule("state")
                        .why("a value that nobody thought of goes the way of all the others, and nobody is told")
                        .fix(format!("here: `{name} kind in ({first}) or other`; the first load then shows what else there is")),
                ),
                Some(v) => {
                    // the other ones that somebody has listed: what are they to this text?
                    let about = self.p.reason(e.span).map(|r| r.because.iter().chain(&r.not).cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
                    let (all, about) = (text.to_lowercase(), about.to_lowercase());
                    let left: Vec<String> = v.iter().filter(|v| !v.trim().is_empty() && !all.contains(&v.trim().to_lowercase()) && !about.contains(&v.trim().to_lowercase())).cloned().collect();
                    if !left.is_empty() {
                        out.push(
                            Fault::new(e.span, format!("the text behind `{}` asks whether `{name}` is {first}. And {}? It does not say", e.name, quoted(&left)))
                                .rule("state")
                                .why("a value beside the ones that are named goes the way of all the others, and nobody would notice")
                                .fix(format!("name {} in the reason behind the columns, or in a comment in the text: what is it here?", if left.len() == 1 { "it" } else { "each of them" }))
                                .fix("or ask for them by name: `not in ('...')`"),
                        );
                    }
                    for w in words.iter().filter(|w| !v.iter().any(|v| v.eq_ignore_ascii_case(w) || v.trim().eq_ignore_ascii_case(w))) {
                        out.push(
                            Fault::new(c.span, format!("the text behind `{}` asks whether `{name}` is '{w}', and that is not one of its values", e.name))
                                .rule("closed-list")
                                .why("a condition that never holds leaves nothing out, or everything, and says nothing")
                                .fix(format!("list it here: `{name} kind in (..., '{w}')`"))
                                .fix("or ask for the value as it is written here"),
                        );
                    }
                }
                None => (),
            }
        }
        let said = self.p.reason(e.span).map(|r| r.because.iter().chain(&r.not).cloned().collect::<Vec<_>>().join(" ").to_lowercase()).unwrap_or_default();
        let numbers: Vec<String> = x.numbers().into_iter().filter(|n| !speaks_of_number(&said, n)).collect();
        let instead: Vec<(String, String)> = x.fallbacks().into_iter().filter(|(c, _)| !speaks_of(&said, c)).collect();
        if numbers.is_empty() && instead.is_empty() {
            return;
        }
        let mut f = Fault::new(e.span, format!("the text behind `{}` decides something that no sentence speaks of", e.name)).rule("why");
        if !numbers.is_empty() {
            f = f.why(format!("somebody chose {}", numbers.join(", ")));
        }
        for (c, all) in instead.iter().take(6) {
            f = f.why(format!("`{all}`: what does it mean that `{c}` is missing, and is that the right thing in its place?"));
        }
        out.push(f.fix("name each of them in the reason behind the columns: `because '...'`, and the other reading that was turned down: `not '...'`").fix("or in the text, on its line or on the one above: `-- why it is so, in at least three words`"));
    }

    /// Columns that say that some rows are not like the others, and that nobody asks.
    fn unasked(&self, out: &mut Vec<Fault>) {
        let used = crate::world::used(self.p);
        for s in self.p.sources.iter().filter(|s| used.iter().any(|u| u.0 == s.name)) {
            let asked = |n: &String| used.contains(&(s.name.clone(), n.clone()));
            let mut unsaid: Vec<(Span, &String)> = vec![];
            for (name, span) in &s.ignores {
                let c = s.columns.iter().find(|c| c.name == *name);
                if asked(name) {
                    out.push(Fault::new(*span, format!("`{name}` is ignored here, and something asks for it")).rule("unused").fix("take it out of `ignores`"));
                } else if self.p.reason(*span).is_none_or(|r| r.because.is_none()) && (marks(name) || c.is_some_and(|c| c.ty == "bool" || c.role != Role::Plain)) {
                    out.push(Fault::new(*span, format!("why does `{name}` not matter?")).rule("why").why("it says that some rows are not like the others").fix(format!("`ignores {name} because '...'`")));
                } else if let Some(w) = self.p.reason(*span).and_then(|r| r.because.as_ref())
                    && (marks(name) || c.is_some_and(|c| c.ty == "bool" || c.role != Role::Plain))
                    && !speaks_of(w, name)
                {
                    unsaid.push((*span, name));
                }
            }
            if let Some((span, _)) = unsaid.first() {
                let all = unsaid.iter().map(|u| format!("`{}`", u.1)).collect::<Vec<_>>().join(", ");
                let one = unsaid.len() == 1;
                out.push(
                    Fault::new(*span, format!("why {} {all} not matter? The reason does not speak of {}", if one { "does" } else { "do" }, if one { "it" } else { "them" }))
                        .rule("why")
                        .why("such a column says that some rows are not like the others, and one reason for many columns hides that")
                        .fix(format!("look at its values, and give it a sentence of its own: `ignores {} because '...'`", unsaid[0].1)),
                );
            }
            for c in s.columns.iter().filter(|c| !asked(&c.name) && !s.ignores.iter().any(|i| i.0 == c.name)) {
                if c.ty != "bool" && c.role == Role::Plain && !marks(&c.name) {
                    continue;
                }
                let first = c.values.as_ref().and_then(|v| v.first()).map_or(c.name.clone(), |v| format!("{} in ('{v}') not (...)", c.name));
                out.push(
                    Fault::new(c.span, format!("nothing asks for `{}`", c.name))
                        .rule("unused")
                        .why(format!("it says that some rows of {} are not like the others; whoever reads a number believes that somebody has thought of that", s.name))
                        .fix(if c.ty == "text" && c.values.is_none() { format!("it decides what counts: list its values, `{} kind in ('...') or other`, and ask for them in `counts when`", c.name) } else { format!("it decides what counts: `counts when {}`", if c.ty == "bool" { format!("not {}", c.name) } else { first }) })
                        .fix(format!("it does not matter here: `ignores {} because '...'`", c.name)),
                );
            }
        }
    }

    /// Two names for one meaning: one of them was meant to be something else.
    fn twins(&self, out: &mut Vec<Fault>) {
        let same = |span: Span, one: &str, two: &str| {
            Fault::new(span, format!("`{two}` says the same as `{one}`"))
                .rule("one-definition")
                .why("what is written twice was meant to be two different things")
                .fix("say what is different")
                .fix(format!("they are one thing: `{two} = {one}`"))
        };
        for e in &self.p.entities {
            let mut seen: BTreeMap<String, &str> = BTreeMap::new();
            for a in e.attrs.iter().filter(|a| !a.name.starts_with('_')) {
                let alias = match &a.expr.e {
                    E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::Null => true,
                    E::Path(p) => !matches!(way(self.p, e, p), Some(Found::Column(_))),
                    _ => false,
                };
                if alias {
                    continue;
                }
                if let Some(one) = seen.insert(self.meant(&a.expr, Some(e)), &a.name) {
                    out.push(same(a.span, one, &a.name));
                }
            }
        }
        let mut seen: BTreeMap<(&str, String), &str> = BTreeMap::new();
        for m in self.p.measures.iter().filter(|m| m.said() && !matches!(m.expr.e, E::Path(_) | E::Num(_) | E::Null)) {
            if let Some(one) = seen.insert((&m.entity, self.meant(&m.expr, self.p.entity(&m.entity))), &m.name) {
                out.push(same(m.span, one, &m.name));
            }
        }
        for q in self.p.outputs.iter().map(|o| &o.question) {
            let root = if q.each.is_some() { self.root(q).ok().flatten() } else { None };
            let mut seen: BTreeMap<String, String> = BTreeMap::new();
            for i in q.items.iter().filter(|i| !matches!(&i.expr.e, E::Path(p) if p.last().is_some_and(|n| n == "*")) && !matches!(i.expr.e, E::Num(_) | E::Text(_) | E::Null)) {
                let name = i.name.clone().unwrap_or_else(|| show(&i.expr));
                if let Some(one) = seen.insert(self.meant(&i.expr, root), name.clone()).filter(|o| *o != name) {
                    out.push(Fault::new(i.expr.span, format!("`{name}` shows the same as `{one}`")).rule("one-definition").why("what is written twice was meant to be two different things").fix("show the other one, or this one once"));
                }
            }
        }
    }

    /// A rule about what counts names every sort of rows that somebody has listed, and says what becomes of the others.
    /// `alike`: only where one of those that are not named looks like one that is (`Expense`, `Other Expense`).
    fn sorts(&self, x: &X, e: &'a Entity, alike: bool, out: &mut Vec<Fault>) {
        let (about, with, rest, no): (&X, Vec<&X>, &[String], bool) = match &x.e {
            E::Bin("and" | "or", a, b) | E::Until(a, _, b, _) => {
                self.sorts(a, e, alike, out);
                self.sorts(b, e, alike, out);
                return;
            }
            E::Not(a) => return self.sorts(a, e, alike, out),
            E::Bin(op @ ("=" | "!="), a, b) => match (&a.e, &b.e) {
                (_, E::Text(_)) => (a, vec![b], &[], *op != "="),
                (E::Text(_), _) => (b, vec![a], &[], *op != "="),
                _ => return,
            },
            E::In(a, list, no, rest) => (a, list.iter().collect(), rest, *no),
            _ => return,
        };
        let Some((_, Column { role: Role::Kind, values: Some(all), open, .. })) = self.behind(about, e) else { return };
        let said: Vec<String> = with.iter().filter_map(|w| if let E::Text(t) = &w.e { Some(t.clone()) } else { None }).collect();
        let left: Vec<String> = all.into_iter().chain(open.then(|| OTHER.to_string())).filter(|v| !said.contains(v) && !rest.contains(v)).collect();
        let inside = |a: &String, b: &String| {
            let (a, b) = (words(a), words(b));
            a.windows(b.len().max(1)).any(|w| w == b)
        };
        if said.is_empty() || left.is_empty() || alike && !left.iter().any(|l| said.iter().any(|s| inside(l, s) || inside(s, l))) {
            return;
        }
        let what = show(about);
        let (yes, not): (Vec<String>, Vec<String>) = if no { (rest.iter().cloned().chain(left.clone()).collect(), said) } else { (said, rest.iter().cloned().chain(left.clone()).collect()) };
        let words = quoted(&left.iter().filter(|t| *t != OTHER).cloned().collect::<Vec<_>>());
        let words = match (words.is_empty(), left.iter().any(|t| t == OTHER)) {
            (false, true) => format!("{words}, and what nobody has listed"),
            (true, _) => "what nobody has listed".to_string(),
            _ => words,
        };
        out.push(
            Fault::new(x.span, format!("and {words}? This rule about `{what}` does not say"))
                .rule("state")
                .why("a value beside the ones that are named often means the same, and nobody would notice that it is left out")
                .fix(format!("place every value: `{what} in ({}) not ({})`, if that is what is meant", quoted(&yes), quoted(&not))),
        );
    }

    /// Is it said by itself what this rule leaves out? A list with two sides does, and a column that is true or false.
    fn speaks(&self, x: &X, e: &'a Entity) -> bool {
        match &x.e {
            E::Bin("and" | "or", a, b) => self.speaks(a, e) && self.speaks(b, e),
            E::Not(a) => self.speaks(a, e),
            E::Bin("=" | "!=", a, b) => [(a, b), (b, a)].into_iter().any(|(a, b)| matches!(b.e, E::Text(_)) && self.behind(a, e).is_some_and(|k| k.1.role != Role::Plain)),
            E::In(a, ..) => self.behind(a, e).is_some_and(|k| k.1.role != Role::Plain),
            E::Path(_) => self.behind(x, e).is_some_and(|k| k.1.ty == "bool"),
            E::Bool(_) => true,
            _ => false,
        }
    }

    /// A number, a day or an order that somebody chose, and a rule that leaves rows out: nothing in the data says that it is right.
    fn unexplained(&self, out: &mut Vec<Fault>) {
        let said = |s: Span| self.p.reason(s).and_then(|r| r.because.as_ref());
        let mut ask = |all: Vec<(Span, String)>| {
            let Some((span, q)) = all.into_iter().find(|(s, _)| said(*s).is_none_or(|w| w.split_whitespace().count() < 3)) else { return };
            let f = match said(span) {
                Some(w) => Fault::new(span, format!("{q} `because '{w}'` does not say it")),
                None => Fault::new(span, format!("{q} Somebody chose this, and nothing says why")),
            };
            out.push(f.rule("why").why("no row can show that it is wrong; a person who reads the reason can").fix("behind the definition: `because '...'`").fix("and the other reading that was turned down: `not '...'`"));
        };
        let all = |x: &X| {
            let mut v = vec![];
            chosen(x, &mut v);
            v
        };
        for e in &self.p.entities {
            for a in &e.attrs {
                ask(all(&a.expr));
            }
            for x in &e.rules {
                let mut v = all(x);
                if v.is_empty() && !self.speaks(x, e) {
                    v.push((x.span, format!("why does one `{}` count and another one not?", e.name)));
                }
                ask(v);
            }
            match &e.from {
                From::Source { only: Some(x), .. } | From::Pair { only: x, .. } => ask(all(x)),
                _ => (),
            }
        }
        for m in self.p.measures.iter().filter(|m| m.said()) {
            ask(all(&m.expr));
        }
        for q in self.p.outputs.iter().map(|o| &o.question) {
            ask(q.items.iter().map(|i| &i.expr).chain(q.by.iter().map(|d| &d.expr)).chain(&q.only).chain(&q.having).flat_map(all).collect());
        }
    }

    /// An order has an amount, and its lines have amounts: a line that is lost shows only where the two are compared.
    fn wholes(&self, out: &mut Vec<Fault>) {
        let amounts = |e: &'a Entity| -> Vec<&'a Column> {
            columns(self.p, e).into_iter().filter(|c| matches!(c.ty.as_str(), "int" | "decimal" | "float") && c.level_at.is_none() && c.unit.as_ref().is_some_and(|u| u.under.is_empty() && !u.over.is_empty())).collect()
        };
        // `currency` of a line and `currency` of its order are one
        let unit = |c: &Column| c.unit.as_ref().map(|u| u.over.clone()).unwrap_or_default();
        let used = crate::world::used(self.p);
        for e in &self.p.entities {
            let From::Source { name, .. } = &e.from else { continue };
            for w in e.links.iter().filter(|l| l.whole).filter_map(|l| self.p.entity(&l.to)) {
                let From::Source { name: whole, .. } = &w.from else { continue };
                if self.p.reason(e.span).is_some_and(|r| r.because.is_some()) {
                    continue;
                }
                let pair = amounts(e).into_iter().filter(|c| used.contains(&(name.clone(), c.name.clone()))).find_map(|c| amounts(w).into_iter().find(|k| unit(k) == unit(c)).map(|k| (c, k)));
                let Some((part, all)) = pair else { continue };
                let both = |t: &BTreeSet<(String, String)>| t.iter().any(|u| u.0 == *name && amounts(e).iter().any(|c| c.name == u.1)) && t.iter().any(|u| u.0 == *whole && amounts(w).iter().any(|c| c.name == u.1));
                let mut held = vec![];
                for (t, x) in self.p.entities.iter().flat_map(|t| t.requires.iter().map(move |r| (t, &r.0))) {
                    let mut o = BTreeSet::new();
                    crate::world::touched(self.p, t, x, &mut BTreeSet::new(), &mut o);
                    held.push(o);
                }
                held.extend(self.p.claims.iter().map(|c| crate::world::asked(self.p, &c.question)));
                if held.iter().any(both) {
                    continue;
                }
                out.push(
                    Fault::new(e.span, format!("a `{}` has an amount (`{}`), and so has each `{}` in it (`{}`): do they add up to it?", w.name, all.name, e.name, part.name))
                        .rule("whole")
                        .why("a part that is lost, or that is there twice, shows only where the two are compared")
                        .fix(format!("inside of `each {}`: `require {} = sum({}.{}) '...'`; `>=` if something else is in it", w.name, all.name, e.name, part.name))
                        .fix(format!("they need not: `because '...'` behind `part of {}`", w.name)),
                );
            }
        }
    }
}
