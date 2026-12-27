//! A program as the sentences its author wrote, one per definition, so that a change can be read without its surroundings.

use crate::ast::*;
use crate::fault::Files;
use crate::lex::Span;

/// Who says the rules about numbers.
pub const RULES: &str = "at every load";

/// `each order`, `money`, `money = amount * eur`
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub owner: String,
    pub name: String,
    pub text: String,
    /// its reason, and what it does not mean
    pub why: String,
}

/// One line without comments; what stands in quotes stays as it is.
fn squeeze(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i, mut from) = (String::new(), 0, 0);
    while i < b.len() {
        let comment = b[i..].starts_with(b"--");
        if !comment && !b[i].is_ascii_whitespace() {
            i = crate::native::skip(b, i, false).filter(|_| b[i] == b'\'').unwrap_or(i + 1);
            continue;
        }
        out += &s[from..i];
        if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        i = if comment { crate::native::skip(b, i, false).unwrap_or(b.len()) } else { i + 1 };
        from = i;
    }
    out += &s[from.min(s.len())..];
    out.trim_end().to_string()
}

pub fn column(c: &Column) -> String {
    let unit = c.unit.as_ref().map(|u| format!(" [{}{}]", if u.over.is_empty() { "1".into() } else { u.over.join("*") }, if u.under.is_empty() { String::new() } else { format!("/{}", u.under.join("*")) })).unwrap_or_default();
    let values = c.values.as_ref().map(|v| format!(" in ({})", v.iter().map(|v| format!("'{v}'")).collect::<Vec<_>>().join(", "))).unwrap_or_default();
    let ty = match c.role {
        Role::State => "state",
        Role::Kind => "kind",
        Role::Plain => c.ty.as_str(),
    };
    let means = match &c.means {
        Some(Means::Value(x)) => format!(" means {}", crate::show::show(x)),
        Some(Means::Unknown) => " means unknown".into(),
        Some(Means::Nothing) => " means none".into(),
        None => String::new(),
    };
    let missing = match (c.null, c.blank) {
        (true, true) => " or null or ''",
        (_, true) => " or ''",
        (true, _) => " or null",
        _ => "",
    };
    if c.role != Role::Plain {
        return format!("{} {ty}{values}{}{missing}{means}", c.name, if c.open { " or other" } else { "" });
    }
    format!("{} {ty}{unit}{}{missing}{means}{values}", c.name, c.level_at.as_ref().map(|d| format!(" at {d}")).unwrap_or_default())
}

fn looks_at_siblings(x: &X) -> bool {
    matches!(&x.e, E::Call(c) if c.per.is_some()) || x.parts().into_iter().any(looks_at_siblings)
}

/// `p` is a program as it was read, before `finish`.
pub fn sentences(p: &Program, files: &Files) -> Vec<Sentence> {
    let text = |x: &X| squeeze(files.text(x.span));
    // a rule and its later versions
    fn rule(head: &str, x: &X, text: &dyn Fn(&X) -> String, out: &mut Vec<(String, Span)>) {
        match &x.e {
            E::Until(old, ..) => {
                rule(head, old, text, out);
                out.push((text(x), x.span));
            }
            _ => out.push((format!("{head}{}", text(x)), x.span)),
        }
    }
    let mut out = vec![];
    let mut say_at = |at: Option<Span>, owner: &str, name: &str, text: String| out.push(Sentence { owner: owner.into(), name: name.into(), text, why: at.and_then(|s| p.reason(s)).map(Reason::text).unwrap_or_default() });
    if let Some(z) = &p.zone {
        say_at(None, "the project", "days", format!("days in '{z}'"));
    }
    for s in &p.sources {
        let owner = format!("source {}", s.name);
        s.columns.iter().for_each(|c| say_at(Some(c.span), &owner, &c.name, column(c)));
        s.ignores.iter().for_each(|(n, at)| say_at(Some(*at), &owner, &format!("ignores {n}"), format!("ignores {n}")));
        if !s.key.is_empty() {
            say_at(None, &owner, "(key)", format!("key {}", s.key.join(", ")));
        }
        if let Some(a) = &s.arrives {
            say_at(None, &owner, "(arrives)", format!("arrives by {a}"));
        }
    }
    for e in &p.entities {
        let owner = format!("each {}", e.name);
        let is = match &e.from {
            From::Source { name, latest, only } => format!(
                "one {} in {name}{}{}",
                e.key.join(", "),
                latest.as_ref().map(|l| format!(" latest by {l}")).unwrap_or_default(),
                only.as_ref().map(|o| format!(" where {}", text(o))).unwrap_or_default()
            ),
            From::Pair { a, b, only } => format!("one ({a}, {b}) where {}", text(only)),
            From::Sql { own, columns, follows } => {
                columns.iter().for_each(|c| say_at(None, &owner, &c.name, column(c)));
                follows.iter().for_each(|f| say_at(None, &owner, &format!("follows {}", f.input), squeeze(files.text(f.span))));
                format!("one {} from {}", e.key.join(", "), squeeze(files.text(own.span)))
            }
        };
        say_at(Some(e.span), &owner, "(is)", is);
        if let Some(o) = &e.stored {
            say_at(Some(o.span), &owner, "(stored)", format!("stored {}", squeeze(files.text(o.span))));
        }
        // `time day = day(at)` says it already
        if let Some(t) = e.time.as_ref().filter(|t| e.attr(t).is_none_or(|a| !files.text(a.span).starts_with("time "))) {
            say_at(None, &owner, "(time)", format!("time {t}"));
        }
        for l in &e.links {
            say_at(Some(l.span), &owner, &format!("-> {}", l.name), squeeze(files.text(l.span)));
        }
        for r in &e.rules {
            let t = text(r);
            say_at(Some(r.span), &owner, "(counts)", if matches!(&r.e, E::Until(..)) { t } else { format!("counts when {t}") });
        }
        for a in &e.attrs {
            let mut v = vec![];
            rule(&format!("{} = ", squeeze(files.text(a.span))), &a.expr, &text, &mut v);
            // which of the siblings are looked at is said elsewhere: here is where a reader needs it
            let siblings = !e.rules.is_empty() && looks_at_siblings(&a.expr);
            v.into_iter().for_each(|(t, at)| say_at(Some(at), &owner, &a.name, if siblings { format!("{t}  (of the {}s that count)", e.name) } else { t }));
        }
        for (x, words) in &e.requires {
            let t = format!("require {}{}", text(x), words.as_ref().map(|w| format!(" '{w}'")).unwrap_or_default());
            say_at(Some(x.span), &owner, &t.clone(), t);
        }
        for m in p.measures.iter().filter(|m| m.entity == e.name) {
            say_at(Some(m.span), &owner, &m.name, format!("{} = {}", squeeze(files.text(m.span)), text(&m.expr)));
        }
    }
    for m in p.measures.iter().filter(|m| m.entity.is_empty()) {
        say_at(Some(m.span), "all", &m.name, format!("{} = {}", squeeze(files.text(m.span)), text(&m.expr)));
    }
    for c in &p.claims {
        say_at(Some(c.span), RULES, &c.text(), squeeze(files.text(c.span)));
    }
    for o in &p.outputs {
        say_at(Some(o.span), "outputs", &o.name, format!("{} = {}", squeeze(files.text(o.span)), squeeze(files.text(o.question.span))));
        if let Some(s) = &o.stored {
            say_at(None, "outputs", &format!("{} (stored)", o.name), format!("{} is stored {}", o.name, squeeze(files.text(s.span))));
        }
        if let Some(c) = &o.closes {
            say_at(None, "outputs", &format!("{} (closes)", o.name), format!("{} closes after {} days, moves up to {} %", o.name, c.after, c.moves));
        }
    }
    for o in &p.objects {
        say_at(None, "the engine", &o.name, format!("{} = {}{}", squeeze(files.text(o.span)), squeeze(files.text(o.own.span)), o.then.as_ref().map(|t| format!(" then {}", squeeze(files.text(t.span)))).unwrap_or_default()));
    }
    for (i, s) in p.sessions.iter().enumerate() {
        say_at(None, "the engine", &format!("(session {i})"), format!("session {}", squeeze(files.text(s.span))));
    }
    out
}

pub type Change = (char, Sentence, Option<Sentence>);

/// Rules that say something else now and still have the reason of before: does it fit? The owner, the sentence, the reason.
pub fn stale(said: &[Change]) -> Vec<&Sentence> {
    let was = |n: &Sentence, o: &Sentence| !n.why.is_empty() && n.why == o.why && n.text != o.text;
    said.iter()
        .filter(|(c, n, before)| match (c, before) {
            ('~', Some(b)) => was(n, b),
            // a `require` is called by its own words
            ('+', _) => said.iter().any(|(c, o, _)| *c == '-' && o.owner == n.owner && was(n, o)),
            _ => false,
        })
        .map(|(_, n, _)| n)
        .collect()
}

/// What is new, gone or not the same: `+`, `-`, and `~` with the sentence of before.
pub fn changes(old: &[Sentence], new: &[Sentence]) -> Vec<Change> {
    let mut out = vec![];
    for n in new {
        if old.contains(n) {
            continue;
        }
        // the sentence it replaces: of the same name, and itself gone
        let before = old.iter().find(|o| o.owner == n.owner && o.name == n.name && !new.contains(o));
        out.push((if before.is_some() { '~' } else { '+' }, n.clone(), before.cloned()));
    }
    for o in old {
        if !new.contains(o) && !new.iter().any(|n| n.owner == o.owner && n.name == o.name && !old.contains(n)) {
            out.push(('-', o.clone(), None));
        }
    }
    out
}

pub fn show(all: &[Change]) -> String {
    let mut s = String::new();
    let mut owner = "";
    for (c, n, before) in all {
        if n.owner != owner {
            owner = &n.owner;
            s += &format!("  {owner}\n");
        }
        let mark = if *c == '-' { '-' } else { '+' };
        match before {
            Some(b) if b.text != n.text => s += &format!("    - {}\n    + {}\n", b.text, n.text),
            Some(_) => s += &format!("      {}\n", n.text),
            None => s += &format!("    {mark} {}\n", n.text),
        }
        for (mark, why) in [('-', before.as_ref().filter(|b| b.why != n.why).map(|b| &b.why)), (mark, Some(&n.why).filter(|w| before.as_ref().is_none_or(|b| b.why != **w)))] {
            s += &why.filter(|w| !w.is_empty()).map(|w| format!("        {mark} {w}\n")).unwrap_or_default();
        }
    }
    s
}
