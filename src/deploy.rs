//! For whoever runs the SQL themselves. Nothing here touches a database: what a change builds again, what has to be asked of the
//! sources, and a script that makes every table beside the one that people read and puts it in its place only if everything holds.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::Checker;
use crate::db::{Beside, Step};
use crate::fault::Result;
use crate::guard;
use crate::native::name_parts;
use crate::refresh::{End, Memory, Plan};
use crate::sql::{Gen, News, q};

/// What a script has to know of a change.
#[derive(Default)]
pub struct Change {
    /// the tables to make again, with the columns that mean what they meant: the name now, and the one before
    pub tables: BTreeMap<String, Vec<(String, String)>>,
    /// objects of the engine that are made in another way
    pub objects: BTreeSet<String>,
}

/// Every table of the new program and what happens to it.
pub fn plan<'a>(old: &mut Gen<'a>, new: &mut Gen<'a>) -> Result<(Vec<(String, String)>, Change)> {
    let mut change = Change::default();
    let before = old.plan()?;
    let m = old.remembers(&before)?;
    let after = new.plan()?;
    let mut out = vec![];
    for o in &new.p.objects {
        match old.p.object(&o.name) {
            None => out.push((o.name.clone(), "new".into())),
            Some(b) if old.object_meaning(b) != new.object_meaning(o) => {
                out.push((o.name.clone(), if o.stays() { "its text is another one: drop the old one first".into() } else { "made again: its text is another one".into() }));
                change.objects.insert(o.name.clone());
            }
            Some(_) => (),
        }
    }
    for st in &after.steps {
        let n = &new.nodes[st.node];
        let round = if n.level == 0 { String::new() } else { format!(", round {}", n.level) };
        out.push((format!("rows of {}{round}", n.entity), new.fate(&n.table, &m, &st.cols, &st.key, &n.stored)));
    }
    for o in after.outs.iter().filter(|o| new.p.outputs.iter().any(|b| b.name == o.o.name)) {
        let house = new.house(o);
        let fate = if o.o.question.each.is_some() {
            match old.p.outputs.iter().find(|b| b.name == o.o.name) {
                None => "new".into(),
                Some(b) if old.print(b)? == new.print(o.o)? => NOTHING.into(),
                Some(_) => "shows something else".into(),
            }
        } else {
            new.fate(&house, &m, &o.cols, &o.asked.dims, &o.stored)
        };
        if fate != NOTHING {
            let had = m.had(&house).0.unwrap_or_default();
            let kept = o.cols.iter().filter_map(|c| had.iter().find(|h| *h == c).or_else(|| had.iter().find(|h| h.1 == c.1)).map(|h| (c.0.clone(), h.0.clone())));
            change.tables.insert(o.o.name.clone(), kept.collect());
        }
        out.push((o.o.name.clone(), fate));
    }
    for o in old.p.outputs.iter().filter(|o| o.stored() && !new.p.outputs.iter().any(|n| n.name == o.name)) {
        out.push((o.name.clone(), "stays as it is, nobody keeps it up to date any more".into()));
    }
    for o in old.p.objects.iter().filter(|o| new.p.object(&o.name).is_none()) {
        out.push((o.name.clone(), "stays as it is, nobody speaks of it any more".into()));
    }
    Ok((out, change))
}

const NOTHING: &str = "nothing to do";

/// What the program expects of its sources, as queries: each gives rows where it does not hold.
/// `since`: only rows that arrived after this moment, judged by what came before them.
fn promised<'a>(g: &mut Gen<'a>, plan: &Plan<'a>, since: Option<&str>) -> Result<Vec<guard::Check>> {
    let mut m = Memory::default();
    let mut ends = BTreeMap::new();
    for s in &g.p.sources {
        ends.insert(s.name.clone(), End::default());
        if let (Some(t), Some(a)) = (since, &s.arrives) {
            let (new, had) = (format!("({} > {})", q(a), g.arrival(s, t)), format!("{} <= {}", q(a), g.arrival(s, t)));
            m.seen.insert(s.name.clone(), End { by: a.clone(), upto: t.to_string(), ..End::default() });
            g.news.insert(s.name.clone(), News { bound: "true".into(), fresh: new.clone(), after: Some(new), known: Some(had), count: 1000, mark: t.to_string(), ..News::default() });
        }
    }
    let out = guard::checks(g, plan, &m, &ends);
    g.news.clear();
    out
}

pub fn promises<'a>(g: &mut Gen<'a>, since: Option<&str>) -> Result<String> {
    let plan = g.plan()?;
    let mut s = String::from("-- Each query gives rows where something does not hold that the program relies on.\n") + &first(g);
    for c in promised(g, &plan, since)? {
        s += &format!("\n-- {}: {}\n{}{};\n", if c.stops { "stop" } else { "look" }, c.name, c.before, c.sql);
    }
    let today = today(g);
    for c in &g.p.claims {
        g.nodes.clear();
        s += &format!("\n-- stop: {}\n{};\n", g.claim_words(c), g.broken(c, &today)?);
    }
    Ok(s)
}

/// What every statement of a script counts on.
pub fn first(g: &Gen) -> String {
    g.p.session(g.d.about().word) + g.d.about().settings
}

/// The day of the newest arrival, as SQL.
fn today(g: &Gen) -> String {
    let arms: Vec<String> = g.p.sources.iter().filter_map(|s| s.arrives.as_ref().filter(|a| s.columns.iter().any(|c| c.name == **a && matches!(c.ty.as_str(), "time" | "date"))).map(|a| (s, a))).map(|(s, a)| format!("SELECT {} AS d FROM {}", g.d.day_of(&format!("max({})", q(a)), None), s.name)).collect();
    if arms.is_empty() { g.d.day(&g.p.now[..10]) } else { format!("(SELECT max(d) FROM ({}) AS a)", arms.join(" UNION ALL ")) }
}

/// `mart.daily` -> `mart.daily__new`
fn beside(name: &str) -> String {
    let mut parts = name_parts(name);
    let last = parts.pop().unwrap_or_default();
    parts.push(format!("{last}__new"));
    parts.iter().map(|p| q(p)).collect::<Vec<_>>().join(".")
}

/// `change`: only what a change of the program touches; without it every table is made again. A month that is over must not move
/// in any number that means what it meant.
pub fn deploy<'a>(g: &mut Gen<'a>, change: Option<&Change>, since: Option<&str>) -> Result<String> {
    let d = g.d;
    let plan = g.plan()?;
    let stop = |table: &str, words: &str| format!("SELECT * FROM {table};\nSELECT {} AS stop FROM {table};\n", d.stop(words));
    let temp = |name: &str, sql: &str| format!("{}\n{sql};\n", d.temp(name));
    let mut steps: Vec<Step> = vec![];
    let checks = promised(g, &plan, since)?;
    for (i, c) in checks.iter().enumerate() {
        let t = format!("check{i}__");
        let made = format!("\n-- {}\n{}{}", if c.stops { "the sources keep their word" } else { "only told" }, c.before, temp(&t, &c.sql));
        steps.push(Step::Ask(made + &if c.stops { stop(&t, &c.name) } else { format!("SELECT {} AS note, * FROM {t};\n", d.text(&c.name)) }));
    }
    let objects = |late: bool| {
        let mut s = String::new();
        for o in g.p.objects.iter().filter(|o| o.late == late && (o.own.engine == "sql" || o.own.engine == d.about().word)) {
            s += &format!("\n-- the object {}\n", o.name);
            s += &if change.is_some_and(|c| c.objects.contains(&o.name)) { g.gone(o) } else { String::new() };
            [Some(&o.own), o.then.as_ref()].into_iter().flatten().for_each(|t| s += &format!("{};\n", t.text().trim().trim_end_matches(';')));
        }
        Step::Ask(s)
    };
    steps.push(objects(false));
    let after = objects(true);
    let today = today(g);
    // from here on everything is computed from the sources: nothing is kept between two runs
    g.nodes.clear();
    for (i, o) in plan.outs.iter().enumerate().filter(|(_, o)| g.p.outputs.iter().any(|p| p.name == o.o.name)) {
        let name = &o.o.name;
        let kept = change.map(|c| c.tables.get(name));
        if kept == Some(None) {
            continue;
        }
        let new = beside(name);
        let asked = g.question(&o.o.question, None)?;
        let names = |v: &[String]| v.iter().map(|c| q(c)).collect::<Vec<_>>();
        let (key, cols) = (names(&asked.dims), names(&[&asked.dims[..], &asked.numbers[..]].concat()));
        steps.push(Step::Ask(format!("\n-- {name}\n")));
        steps.push(Step::Beside(Beside { name: name.clone(), new: new.clone(), sql: asked.sql.clone(), key, cols, stored: o.stored.clone() }));
        let old = format!("out{i}__");
        // what means the same as before: then months that are over stay what they were
        let kept: Vec<(String, String)> = kept.flatten().cloned().unwrap_or_else(|| asked.dims.iter().chain(&asked.numbers).map(|c| (c.clone(), c.clone())).collect());
        let judged = |n: &String| kept.iter().any(|k| k.0 == *n);
        if Checker::time_dim(&o.o.question).is_some() && o.o.question.each.is_none() && asked.dims.iter().all(judged) {
            let list = |f: &dyn Fn(&(String, String)) -> String| kept.iter().map(f).collect::<Vec<_>>().join(", ");
            let (of, t) = if crate::sql::hides(&kept.iter().map(|k| (k.1.clone(), k.0.clone())).collect::<Vec<_>>()) { ("t.", " AS t") } else { ("", "") };
            let (now, before) = (list(&|k| q(&k.0)), list(&|k| if k.0 == k.1 { format!("{of}{}", q(&k.0)) } else { format!("{of}{} AS {}", q(&k.1), q(&k.0)) }));
            // the table that people read; before the first time there is none
            let (make, home) = d.before(name, &new, &format!("{old}_was"), &kept);
            let diff = temp(&format!("{old}_diff"), &format!("SELECT {now}, 1 AS is_new__ FROM {new} UNION ALL SELECT {before}, 0 AS is_new__ FROM {home}{t}"));
            if let Some(moves) = g.closed(o, &old, &format!("(SELECT {before} FROM {home}{t}) AS b"), &today, &judged) {
                steps.push(Step::Ask(make + &diff + &temp(&format!("{old}_closed"), &moves) + &stop(&format!("{old}_closed"), &format!("{name} moves in a month that was over"))));
            }
        }
    }
    // tables as they are now, before anybody reads them
    let made: Vec<&crate::ast::Output> = plan.outs.iter().map(|o| o.o).filter(|o| g.p.outputs.iter().any(|p| p.name == o.name) && change.is_none_or(|c| c.tables.contains_key(&o.name))).collect();
    if !made.is_empty() {
        steps.push(Step::Ask(format!("\n-- a first look: is that right?\n{}", crate::first::look(g, &made, &|o| Some(beside(&o.name)))?)));
    }
    for (i, c) in g.p.claims.iter().enumerate() {
        steps.push(Step::Ask(format!("\n-- a rule about numbers\n{}{}", temp(&format!("rule{i}__"), &g.broken(c, &today)?), stop(&format!("rule{i}__"), &g.claim_words(c)))));
    }
    steps.extend([Step::Ask("\n-- everything holds\n".to_string()), Step::Swap, after]);
    let mut s = String::from("-- Every table is made beside the one that people read. It takes its place only if everything holds; else this script stops and nothing has changed.\n");
    s += &(first(g) + &d.deploy(&steps));
    // a question that the database does not take must not stand in the way of the tables: all of it is done before
    let texts: Vec<String> = if made.is_empty() { vec![] } else { crate::first::texts(g, &made)?.into_iter().filter(|t| t.1).map(|t| t.0).collect() };
    if !texts.is_empty() {
        s += &format!("\n-- everything is in its place. What the texts of SQL leave out, multiply and put in the place of something else: is that right?\n{}", crate::first::in_order(&texts));
    }
    Ok(s)
}
