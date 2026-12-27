//! What somebody has to know before they touch a number: what it means and why, what must hold, who else is made of it,
//! and what is taken on trust because no row could ever show that it is wrong.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::check::{Checker, Found, find, kept, unit_name, way};
use crate::fault::Files;
use crate::sentences::{RULES, Sentence, sentences};
use crate::show::show;

/// The definitions behind some questions, by the owner and the name that the sentences give them.
pub struct Uses<'a> {
    p: &'a Program,
    pub all: BTreeSet<(String, String)>,
    pub things: BTreeSet<String>,
}

impl<'a> Uses<'a> {
    pub fn of(p: &'a Program, q: &Question) -> Uses<'a> {
        let mut u = Uses { p, all: BTreeSet::new(), things: BTreeSet::new() };
        u.question(q);
        u
    }

    fn question(&mut self, q: &Question) {
        let types = Checker::of_parts(self.p);
        q.items.iter().map(|i| &i.expr).chain(&q.having).for_each(|x| self.walk(x, None));
        let root = q.each.as_ref().and_then(|e| self.p.entity(e));
        let homes: Vec<&'a Entity> = root.into_iter().chain(types.all_homes(q).iter().filter_map(|h| self.p.entity(h))).collect();
        for home in homes {
            self.thing(home);
            for x in q.by.iter().map(|d| &d.expr).chain(&q.only) {
                match types.place(x, home, root) {
                    Ok(x) => self.walk(&x, Some(home)),
                    Err(_) => self.walk(x, Some(home)),
                }
            }
            if q.each.is_some() {
                types.listed_items(kept(q.clone()), home).iter().for_each(|i| self.walk(&i.expr, Some(home)));
            }
        }
    }

    /// Whatever decides which rows it has.
    fn thing(&mut self, e: &'a Entity) {
        if !self.things.insert(e.name.clone()) {
            return;
        }
        match &e.from {
            From::Source { latest, only, .. } => {
                latest.iter().for_each(|l| self.name(std::slice::from_ref(l), e));
                only.iter().for_each(|x| self.walk(x, Some(e)));
            }
            From::Pair { a, b, only } => {
                [a, b].into_iter().filter_map(|s| self.p.entity(s)).for_each(|s| self.thing(s));
                self.walk(only, Some(e));
            }
            From::Sql { own, columns, .. } => {
                self.all.extend(columns.iter().map(|c| (format!("each {}", e.name), c.name.clone())));
                for s in own.sources().into_iter().filter_map(|s| self.p.source(s)) {
                    self.all.extend(s.columns.iter().map(|c| (format!("source {}", s.name), c.name.clone())));
                }
                own.questions().for_each(|q| self.question(q));
            }
        }
        e.key.iter().chain(&e.time).for_each(|k| self.name(std::slice::from_ref(k), e));
        e.rules.iter().chain(e.requires.iter().map(|r| &r.0)).for_each(|x| self.walk(x, Some(e)));
        e.links.iter().filter(|l| l.whole).for_each(|l| self.link(l, e));
    }

    fn link(&mut self, l: &'a Link, e: &'a Entity) {
        if self.all.insert((format!("each {}", e.name), format!("-> {}", l.name))) {
            l.on.iter().chain(&l.as_of).for_each(|x| self.walk(x, Some(e)));
            self.p.entity(&l.to).into_iter().for_each(|t| self.thing(t));
        }
    }

    fn walk(&mut self, x: &X, home: Option<&'a Entity>) {
        match (&x.e, home) {
            (E::Path(v), Some(e)) => self.name(v, e),
            (E::Path(v), None) if v.len() == 1 => self.number(&v[0]),
            (E::Path(v), None) => {
                if let Some(e) = v.first().and_then(|n| self.p.entity(n)) {
                    self.thing(e);
                    self.name(&v[1..], e);
                }
            }
            (E::Call(c), _) => self.all.extend(c.objects.iter().map(|o| ("the engine".to_string(), o.clone()))),
            _ => (),
        }
        x.parts().into_iter().for_each(|y| self.walk(y, home));
    }

    fn number(&mut self, name: &str) {
        let Some(m) = self.p.measure(name) else { return };
        let home = self.p.entity(&m.entity);
        if m.said() && self.all.insert((home.map_or("all".to_string(), |e| format!("each {}", e.name)), m.name.clone())) {
            home.into_iter().for_each(|e| self.thing(e));
            self.walk(&m.expr, home);
        }
    }

    fn name(&mut self, v: &[String], e: &'a Entity) {
        let Some(first) = v.first() else { return };
        self.thing(e);
        match way(self.p, e, v).or_else(|| find(self.p, e, first)) {
            Some(Found::Link(l)) => {
                self.link(l, e);
                self.p.entity(&l.to).into_iter().for_each(|t| self.name(&v[1..], t));
            }
            Some(Found::Attr(a)) => {
                if self.all.insert((format!("each {}", e.name), a.name.clone())) {
                    self.walk(&a.expr, Some(e));
                }
            }
            Some(Found::Column(c)) => {
                let owner = match &e.from {
                    From::Source { name, .. } => format!("source {name}"),
                    _ => format!("each {}", e.name),
                };
                self.all.insert((owner, c.name.clone()));
            }
            // a part of this thing, or the other side of a pair
            None => match self.p.entity(first).filter(|k| k.name != e.name) {
                Some(k) => {
                    k.links.iter().filter(|l| l.to == e.name).for_each(|l| self.link(l, k));
                    self.thing(k);
                    self.name(&v[1..], k);
                }
                None => self.number(first),
            },
        }
    }

    /// Is this sentence about something in it?
    fn speaks(&self, owner: &str, name: &str) -> bool {
        let whole = name.starts_with('(') || name.starts_with("require ") || name.starts_with("follows ");
        self.all.contains(&(owner.to_string(), name.to_string())) || whole && (owner.strip_prefix("each ").is_some_and(|e| self.things.contains(e)) || owner.starts_with("source ") && self.all.iter().any(|a| a.0 == owner))
    }

    fn sources(&self) -> BTreeSet<String> {
        self.all.iter().filter_map(|(o, _)| o.strip_prefix("source ").map(str::to_string)).collect()
    }

    /// Definitions that both are made of, without the columns of sources.
    fn shared(&self, other: &Uses) -> Vec<String> {
        self.all.intersection(&other.all).filter(|(o, n)| !o.starts_with("source ") && !n.starts_with("-> ")).map(|(_, n)| n.clone()).collect()
    }
}

/// Something that the numbers hang on and that no check could refute.
pub struct Trusted {
    pub owner: String,
    pub name: String,
    pub words: String,
}

/// An amount of money: `EUR`, or whatever a column says.
fn money(u: &crate::check::Unit) -> bool {
    u.iter().any(|(n, k)| *k > 0 && (n.starts_with('@') || n.len() == 3 && n.bytes().all(|b| b.is_ascii_uppercase())))
}

/// `p`: finished.
pub fn trust(p: &Program) -> Vec<Trusted> {
    let mut out: Vec<Trusted> = vec![];
    let mut say = |owner: String, name: &str, words: String| out.push(Trusted { owner, name: name.into(), words });
    let types = kept(p.clone());
    let mut c = Checker::of_parts(types);
    let used: Vec<Uses> = p.outputs.iter().map(|o| Uses::of(p, &o.question)).collect();
    // columns that somebody adds up or multiplies
    let mut amounts: BTreeSet<(String, String)> = BTreeSet::new();
    p.measures.iter().filter(|m| m.said()).for_each(|m| amounts.extend(Uses::of(p, &Question { items: vec![Named { expr: X::path(&[&m.name], m.span), name: None }], by: vec![], each: None, only: None, having: None, span: m.span }).all));
    for s in p.sources.iter().filter(|s| used.iter().any(|u| u.sources().contains(&s.name))) {
        let owner = format!("source {}", s.name);
        if s.arrives.is_none() {
            say(owner.clone(), "(arrives)", format!("{} does not say when a row arrived: a strange load of it is not noticed", s.name));
        }
        for k in &s.columns {
            let name = format!("{}.{}", s.name, k.name);
            if k.open {
                say(owner.clone(), &k.name, format!("{name} may hold a value that is not listed: a new one is told, and nothing stops"));
            }
            if let Some(Means::Value(x)) = &k.means {
                say(owner.clone(), &k.name, format!("where {name} is empty it is read as {}", show(x)));
            }
            let mine = amounts.contains(&(owner.clone(), k.name.clone()));
            if mine && matches!(k.ty.as_str(), "decimal" | "float") && k.unit.is_none() && k.level_at.is_none() {
                say(owner.clone(), &k.name, format!("nobody says what {name} is measured in"));
            }
            if mine && k.ty == "float" && k.unit.is_some() {
                say(owner.clone(), &k.name, format!("{name} is an amount kept as a float: its last digits are not exact"));
            }
        }
    }
    for e in &p.entities {
        let owner = format!("each {}", e.name);
        if let From::Source { name, only: Some(x), .. } = &e.from {
            say(owner.clone(), "(is)", format!("rows of {name} that are not `{}` are left out of everything about a {}, and nothing counts them", show(x), e.name));
        }
        if let From::Sql { own, .. } = &e.from {
            say(owner.clone(), "(is)", format!("`{}` is a text of {}: its keys and promises are checked at every load, its meaning is not", e.name, if own.engine == "sql" { "SQL" } else { &own.engine }));
        }
        for l in e.links.iter().filter(|l| l.oldest == Some(None)) {
            say(owner.clone(), &format!("-> {}", l.name), format!("the {} of a {} may be however old", l.name, e.name));
        }
    }
    let of = |m: &Measure| if m.entity.is_empty() { "all".to_string() } else { format!("each {}", m.entity) };
    // an engine gives the number, its author the unit
    let own = |x: &X| {
        fn find(x: &X) -> Option<(&str, &UnitText)> {
            match &x.e {
                E::Call(c) if c.native().is_some() && c.unit.is_some() => c.unit.as_ref().map(|u| (c.name.as_str(), u)),
                _ => x.parts().into_iter().find_map(find),
            }
        }
        find(x).map(|(n, _)| n.to_string())
    };
    for (owner, name, x) in p.entities.iter().flat_map(|e| e.attrs.iter().map(move |a| (format!("each {}", e.name), &a.name, &a.expr))).chain(p.measures.iter().map(|m| (of(m), &m.name, &m.expr))) {
        if let Some(f) = own(x) {
            say(owner, name, format!("the unit of `{name}` is what its author says: `{f}` belongs to the engine"));
        }
    }
    // two witnesses are two only if they come from two places
    let mut compared: BTreeSet<(String, String)> = BTreeSet::new();
    for r in &p.claims {
        let side = |i: usize| Uses::of(p, &Question { items: vec![r.question.items[i].clone()], by: vec![], each: None, only: None, having: None, span: r.span });
        let (a, b) = (side(0), side(1));
        if a.sources().is_empty() || b.sources().is_empty() {
            continue;
        }
        if a.sources() == b.sources() {
            say(RULES.into(), &r.text(), format!("`{}` compares {} with itself: a mistake of the source is on both sides", r.text(), a.sources().into_iter().collect::<Vec<_>>().join(", ")));
        } else {
            compared.extend(a.all.iter().chain(&b.all).cloned());
        }
    }
    for m in p.measures.iter().filter(|m| m.said()) {
        let Ok(i) = c.number(kept(X::path(&[&m.name], m.span)), None) else { continue };
        let shown = used.iter().any(|u| u.all.contains(&(of(m), m.name.clone())));
        if shown && money(&i.unit) && matches!(i.sum, crate::check::Sum::Flow(_)) && !compared.contains(&(of(m), m.name.clone())) {
            say(of(m), &m.name, format!("no rule compares `{}` [{}] with another source", m.name, unit_name(&i.unit)));
        }
    }
    for o in &p.outputs {
        if let Some(c) = o.closes.as_ref().filter(|c| c.after > 35 || c.moves.parse::<f64>().is_ok_and(|m| m > 1.0)) {
            say("outputs".into(), &format!("{} (closes)", o.name), format!("{} may move by {} % until and after {} days have passed since a month was over", o.name, c.moves, c.after));
        }
    }
    out
}

fn kind(o: &Output) -> &'static str {
    match o.kind {
        Kind::Table => "",
        Kind::Panel => "panel ",
        Kind::Alert => "alert ",
        Kind::Export => "export ",
    }
}

/// All that an agent or a person needs before a change of this table, on one page. `raw`: the program as it was read.
pub fn contract(raw: &Program, done: &Program, files: &Files, o: &Output) -> String {
    let mine = Uses::of(done, &o.question);
    let mut said = sentences(raw, files);
    said.retain(|s| if s.owner == "outputs" { s.name == o.name || s.name == format!("{} (closes)", o.name) || s.name == format!("{} (stored)", o.name) } else { s.owner != RULES && mine.speaks(&s.owner, &s.name) });
    let mut s = String::new();
    let (asked, rest): (Vec<Sentence>, Vec<Sentence>) = said.into_iter().partition(|s| s.owner == "outputs");
    for a in &asked {
        s += &format!("{}\n", a.text);
        s += &if a.why.is_empty() { String::new() } else { format!("    {}\n", a.why) };
    }
    let (rules, rest): (Vec<Sentence>, Vec<Sentence>) = rest.into_iter().partition(|s| s.name.starts_with("require "));
    let (source, meaning): (Vec<Sentence>, Vec<Sentence>) = rest.into_iter().partition(|s| s.owner.starts_with("source "));
    let list = |title: &str, all: &[Sentence]| {
        let mut s = String::new();
        let mut owner = "";
        for x in all {
            if x.owner != owner {
                owner = &x.owner;
                s += &format!("  {owner}\n");
            }
            s += &format!("    {}\n", x.text);
            s += &if x.why.is_empty() { String::new() } else { format!("        {}\n", x.why) };
        }
        if s.is_empty() { s } else { format!("\n{title}\n{s}") }
    };
    s += &list("What it says", &meaning);
    s += &list("What it is made of", &source);
    let columns: Vec<[String; 4]> = Checker::new(done).describe().into_iter().filter(|r| r[0] == o.name).collect();
    let wide = |i: usize| columns.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let (a, b) = (wide(1), wide(2));
    s += "\nColumns\n";
    for [_, n, t, w] in &columns {
        s += &format!("  {}\n", format!("{n:<a$}  {t:<b$}  {w}").trim_end());
    }
    // a rule about numbers that speaks of one of its numbers
    let numbers: Vec<Uses> = done.claims.iter().map(|c| Uses::of(done, &c.question)).collect();
    let held: Vec<Sentence> = sentences(raw, files).into_iter().filter(|s| s.owner == RULES).zip(&numbers).filter(|(_, u)| !u.shared(&mine).is_empty()).map(|(s, _)| s).collect();
    s += &list("What must hold", &rules.into_iter().chain(held).collect::<Vec<_>>());
    if Checker::time_dim(&o.question).is_some() && o.stored() && o.question.each.is_none() {
        let c = o.closes.clone().unwrap_or(Closes { after: 35, moves: "1".into() });
        s += &format!("  a month is over {} days after its end: from then on what adds up may move by {} %\n", c.after, c.moves);
    }
    let agreed: Vec<&Example> = done.examples.iter().filter(|e| e.then.iter().any(|t| t.0 == o.name)).collect();
    if !agreed.is_empty() {
        s += &format!("\nAgreed examples\n{}", agreed.iter().map(|e| format!("  '{}'\n", e.title)).collect::<String>());
    }
    let others: BTreeMap<String, Vec<String>> = done.outputs.iter().filter(|p| p.name != o.name).map(|p| (format!("{}{}", kind(p), p.name), Uses::of(done, &p.question).shared(&mine))).filter(|(_, v)| !v.is_empty()).collect();
    if !others.is_empty() {
        s += &format!("\nMade of the same definitions: a change moves them too\n{}", others.iter().map(|(n, v)| format!("  {n}  ({})\n", v.join(", "))).collect::<String>());
    }
    let open: Vec<String> = trust(done).into_iter().filter(|t| mine.speaks(&t.owner, &t.name) || t.owner == "outputs" && t.name.starts_with(&format!("{} (", o.name)) || t.owner == RULES && !numbers.is_empty() && done.claims.iter().zip(&numbers).any(|(c, u)| c.text() == t.name && !u.shared(&mine).is_empty())).map(|t| format!("  {}\n", t.words)).collect();
    if !open.is_empty() {
        s += &format!("\nTaken on trust: no row could show that it is wrong\n{}", open.concat());
    }
    s
}
