//! Questions asked to new rows before anything is written. Nobody writes these checks: they are what the program already says.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::ast::*;
use crate::check::{Ty, first_name};
use crate::fault::Result;
use crate::refresh::{Cause, End, Memory, Plan};
use crate::db::Db;
use crate::sql::{Gen, News, at, ours, q};

/// One check: a SELECT of violations, at most a few rows, and the words for them.
#[derive(Default)]
pub struct Check {
    pub name: String,
    /// what must run before it
    pub before: String,
    pub sql: String,
    pub stops: bool,
    /// old rows of this source are not those of the last run: what reads it is built again
    pub again: Option<String>,
    /// numbers of this source are of another size than before
    pub unit_of: Option<String>,
}

/// The columns that the database really has.
pub fn shape(p: &Program, d: Db) -> String {
    let names = p.sources.iter().map(|s| format!("'{}'", crate::native::without_quotes(&s.name))).collect::<Vec<_>>().join(", ");
    d.columns_of(&names) + ";\n"
}

/// Where the description of a source is not what the database has.
pub fn misfits(p: &Program, rows: &[Value], d: Db) -> Vec<String> {
    let mut out = vec![];
    for s in &p.sources {
        let real: Vec<(&str, &str)> = rows.iter().filter(|r| r["source"] == crate::native::without_quotes(&s.name).as_str()).filter_map(|r| Some((r["col"].as_str()?, r["is_type"].as_str()?))).collect();
        if real.is_empty() {
            let where_is = if crate::native::name_parts(&s.name).len() < 2 { ": its name has to say in which schema it is" } else { "" };
            out.push(format!("there is no table {}{where_is}", s.name));
            continue;
        }
        differ(&s.name, &s.columns, &real, d, &mut out);
    }
    out
}

fn differ(name: &str, columns: &[Column], real: &[(&str, &str)], d: Db, out: &mut Vec<String>) {
    for c in columns {
        match real.iter().find(|r| r.0 == c.name) {
            None => out.push(format!("{name} has no column `{}`", c.name)),
            Some((_, ty)) if fits(&c.ty, ty, d) => (),
            Some((_, ty)) => out.push(format!("{name}.{} is {ty}, the description says {}", c.name, c.ty)),
        }
    }
}

/// Is that what the description says?
fn fits(said: &str, real: &str, d: Db) -> bool {
    let bare = d.bare_type(real);
    if crate::world::own_type(said) {
        let plain = |t: &str| t.split_whitespace().collect::<String>().replace(['`', '"'], "").to_lowercase();
        return plain(&d.bare_type(&crate::world::type_name(said, d))) == plain(&bare);
    }
    // a whole number can be read as a decimal one, and one engine keeps bool as a small number
    d.family(real).is_some_and(|f| said == f || (said == "decimal" && f == "int")) || (said == "bool" && bare.eq_ignore_ascii_case("uint8"))
}

/// Texts of SQL that are new, or new to this database.
pub fn new_texts<'a>(g: &Gen<'a>, plan: &Plan<'a>, m: &Memory) -> Result<Vec<(&'a Entity, String)>> {
    let mut out = vec![];
    for st in &plan.steps {
        let n = &g.nodes[st.node];
        let e = g.entity(&n.entity);
        if let From::Sql { own, .. } = &e.from
            && n.level == 0
            && (m.distrust || !st.known(m, &n.table))
        {
            let b = g.bare();
            out.push((e, b.own_table(own, &b.own_rows(e, own)?)));
        }
    }
    Ok(out)
}

/// Tables that are stored in the author's own way for the first time: each is made once, empty, before anything is written.
pub fn new_stores<'a>(g: &Gen<'a>, plan: &Plan<'a>, m: &Memory) -> Result<Vec<(String, String)>> {
    let new = |table: &str, k: &crate::db::Kept| m.distrust || m.had(table).1.as_ref() != Some(&k.print);
    let one = |name: &str, k: &crate::db::Kept, sql: String| (name.to_string(), g.d.try_kept(k, &sql));
    let mut out = vec![];
    for n in &g.nodes {
        if let Some(k) = n.stored.as_ref().filter(|k| new(&n.table, k)) {
            let need: Vec<(String, X)> = n.cols.iter().map(|c| (c.name.clone(), c.x.clone())).collect();
            out.push(one(&n.entity, k, g.bare().computed(g.entity(&n.entity), &need, None, None, None)?));
        }
    }
    for o in &plan.outs {
        if let Some(k) = o.stored.as_ref().filter(|k| new(&g.house(o), k)) {
            out.push(one(&o.o.name, k, g.bare().question(&o.o.question, None)?.sql));
        }
    }
    Ok(out)
}

/// The engine says which columns a text has, without running it.
pub fn told(texts: &[(&Entity, String)], d: Db) -> String {
    texts.iter().map(|(e, t)| format!("SELECT '{}' AS thing__;\n{};\n", e.name, d.describe(t))).collect()
}

/// Where a text gives something else than its description says.
pub fn odd_texts(texts: &[(&Entity, String)], rows: &[Value], d: Db) -> Vec<String> {
    let mut out = vec![];
    for (e, _) in texts {
        let From::Sql { columns, .. } = &e.from else { continue };
        let mine = rows.iter().skip_while(|r| r["thing__"] != e.name.as_str()).skip(1).take_while(|r| r["thing__"].is_null());
        let real: Vec<(&str, &str)> = mine.filter_map(|r| Some((r["name"].as_str()?, r["type"].as_str()?))).collect();
        differ(&format!("the SQL of `{}`:", e.name), columns, &real, d, &mut out);
        let mut seen = BTreeSet::new();
        out.extend(real.iter().filter(|r| !seen.insert(r.0)).map(|r| format!("the SQL of `{}` gives two columns `{}`: which of them is meant?", e.name, r.0)));
    }
    out
}

/// Texts that see old versions of a row beside the new one, as long as the engine likes.
pub fn old_versions(p: &Program, texts: &[(&Entity, String)]) -> Vec<String> {
    let mut out = vec![];
    for (e, _) in texts {
        let From::Sql { own, .. } = &e.from else { continue };
        for piece in &own.pieces {
            if let Piece::Source(t) = piece
                && !t.last
                && p.source(&t.name).is_some_and(|s| s.merges)
            {
                out.push(format!("`{}` reads {} without FINAL: it sees old versions of a row until that table throws them away; right only if the text takes the newest one itself", e.name, t.name));
            }
        }
    }
    out
}

/// The rows of a text that this run has to look at: all of them, or those that it asks for again; none if it runs nothing.
fn judged<'a>(g: &Gen<'a>, plan: &Plan<'a>, m: &Memory, e: &'a Entity, own: &'a Own) -> Result<Vec<String>> {
    let step = |j: usize| plan.steps.iter().find(|s| s.node == j);
    let Some(st) = plan.steps.iter().find(|s| g.nodes[s.node].entity == e.name && g.nodes[s.node].level == 0) else { return Ok(vec![]) };
    let news = |s: &String| g.news.get(s);
    let fresh: Vec<String> = crate::world::sources_inside(g.p, own).into_iter().chain(g.p.behind_objects(&own.objects).unwrap_or_default()).filter(|s| !news(s).is_some_and(|n| n.quiet)).collect();
    let timely = |s: &crate::refresh::Step| s.whole.is_some() || s.causes.iter().any(|c| matches!(c, Cause::Clock { .. } | Cause::Pairs { clock: true, .. } | Cause::Text { clock: true, .. }));
    let later = m.now.as_ref() != Some(&g.p.now) && (timely(st) || st.causes.iter().any(|c| matches!(c, Cause::Text { nodes, .. } if nodes.iter().any(|j| step(*j).is_some_and(timely)))));
    let mut b = g.bare();
    if !m.distrust && st.whole.is_none() && st.known(m, &g.nodes[st.node].table) && !later && !fresh.iter().any(|s| news(s).is_some_and(|n| n.behind)) {
        if fresh.is_empty() {
            return Ok(vec![]);
        }
        // only what it follows is new: two rows with one key have the same values, so they are both among these
        let holes = Own { pieces: own.pieces.iter().filter(|p| matches!(p, Piece::Rows(_))).cloned().collect(), ..own.clone() };
        let through = crate::world::sources_inside(g.p, &holes);
        let causes: Vec<&Cause> = st.causes.iter().filter(|c| matches!(c, Cause::Follow { input, node: None, names, .. } if fresh.contains(input) && !through.contains(input) && names.iter().all(|n| e.key.contains(n)))).collect();
        if fresh.iter().all(|s| causes.iter().any(|c| matches!(c, Cause::Follow { input, .. } if input == s))) {
            let mut out = vec![];
            for f in g.followed(st, &causes)? {
                let table = format!("({})", f.values);
                b.limits = f.limits(e, &table);
                let nulls = f.names.iter().any(|n| g.nullable(&at(e.span, &[n]), e));
                out.push(format!("(SELECT * FROM {} AS t WHERE {})", b.own_table(own, &b.own_rows(e, own)?), g.d.among(&f.names.iter().map(|n| format!("t.{}", q(n))).collect::<Vec<_>>(), &table, nulls)));
            }
            return Ok(out);
        }
    }
    Ok(vec![b.own_table(own, &b.own_rows(e, own)?)])
}

/// How far this source was read, if it was read by the same column.
fn had<'a>(m: &'a Memory, s: &Source) -> Option<&'a End> {
    m.seen.get(&s.name).filter(|e| Some(&e.by) == s.arrives.as_ref())
}

/// One row per source that says when its rows arrived: its newest arrival, and how many rows lie before and at the old and the new end.
pub fn arrivals(g: &Gen, m: &Memory) -> String {
    let count = |cond: String| g.d.count_if(&cond);
    let one = |s: &Source| {
        let Some(a) = &s.arrives else {
            // nobody can say which of its rows are new, but whether they are all gone
            return Some(format!("SELECT '{0}' AS source__, '' AS upto__, count(*) AS before__, 0 AS at__, count(*) AS older__, 0 AS same__, 0 AS none__, 0 AS keys__, '' AS since__, '' AS print__, '' AS again__ FROM {0};\n", s.name));
        };
        let a = q(a);
        let (older, same) = had(m, s).map(|e| g.arrival(s, &e.upto)).map_or(("0".into(), "0".into()), |v| (count(format!("{a} < {v}")), count(format!("{a} = {v}"))));
        let time = s.columns.iter().any(|c| Some(&c.name) == s.arrives.as_ref() && c.ty == "time");
        let as_text = |v: &str| g.d.arrival_text(v, time);
        let text = as_text("top__");
        // the last rows once more as they are now, and as they were seen by the last run
        let low = format!("(SELECT min({a}) FROM (SELECT {a} FROM {0} WHERE {a} IS NOT NULL ORDER BY {a} DESC LIMIT 100000) AS l)", s.name);
        let says = |from: String, to: String| format!("(SELECT {} FROM {} WHERE {a} >= {from} AND {a} <= {to})", g.d.as_text(&format!("sum({})", g.d.hash(&crate::habit::plain(s)))), s.name);
        let (since, print, again) = if s.merges || crate::habit::plain(s).is_empty() {
            ("''".to_string(), "''".to_string(), "''".to_string())
        } else {
            let again = had(m, s).filter(|e| !e.since.is_empty()).map_or("''".into(), |e| says(g.arrival(s, &e.since), g.arrival(s, &e.upto)));
            (as_text(&low), says(low.clone(), format!("(SELECT max({a}) FROM {})", s.name)), again)
        };
        // rows of a table that merges come and go, its keys do not
        let keys = g.whole_source(&s.name).map_or("0".into(), |(e, _)| g.d.count_keys(&g.key_read(e).join(", ")));
        Some(format!(
            "SELECT '{0}' AS source__, {text} AS upto__, {1} AS before__, {2} AS at__, {older} AS older__, {same} AS same__, {3} AS none__, {keys} AS keys__, {since} AS since__, {print} AS print__, {again} AS again__ FROM {0} CROSS JOIN (SELECT max({a}) AS top__ FROM {0}) AS t__ GROUP BY top__;\n",
            s.name,
            count(format!("{a} < top__")),
            count(format!("{a} = top__")),
            count(format!("{a} IS NULL"))
        ))
    };
    g.p.sources.iter().filter_map(one).collect()
}

/// What a run knows before it reads anything else.
pub struct Arrived {
    /// how far this run reads each source
    pub ends: BTreeMap<String, End>,
    /// how far each one had been read, with how many of these rows are still there
    still: BTreeMap<String, (u64, u64)>,
    /// sources whose old rows are not those of the last run
    pub behind: BTreeSet<String>,
    /// what stops the run, or is worth a note
    pub lines: Vec<String>,
    pub stop: bool,
}

pub fn arrived(g: &Gen, m: &Memory, rows: &[Value]) -> Arrived {
    let mut out = Arrived { ends: BTreeMap::new(), still: BTreeMap::new(), behind: BTreeSet::new(), lines: vec![], stop: false };
    for s in &g.p.sources {
        let row = rows.iter().find(|r| r["source__"] == s.name.as_str());
        let n = |k: &str| row.and_then(|r| r[k].as_u64()).unwrap_or(0);
        let text = |k: &str| row.and_then(|r| r[k].as_str()).map(|t| t.trim_end_matches("+00").to_string()).unwrap_or_default();
        let Some(a) = &s.arrives else {
            if let Some(then) = m.seen.get(&s.name).filter(|h| h.by.is_empty()) {
                out.fewer(s, n("before__"), then.before);
            }
            out.ends.insert(s.name.clone(), End { before: n("before__"), ..End::default() });
            continue;
        };
        if n("none__") > 0 {
            out.stop = true;
            out.lines.push(format!("stopped: {} has {} rows without a time of arrival (`{a}`): no run would ever see that they are new", s.name, n("none__")));
        }
        let upto = text("upto__");
        let keys = g.whole_source(&s.name).is_some();
        out.ends.insert(s.name.clone(), End { by: a.clone(), upto, before: if keys { n("keys__") } else { n("before__") }, at: n("at__"), since: text("since__"), print: marked(s, &text("print__")) });
        out.still.insert(s.name.clone(), (n("older__"), n("same__")));
        let Some(had) = m.seen.get(&s.name).filter(|h| !h.by.is_empty()) else { continue };
        if had.by != *a {
            out.behind.insert(s.name.clone());
            out.lines.push(format!("note: the rows of {} are found by `{a}` now, not by `{}`: what reads it is built again", s.name, had.by));
            continue;
        }
        // versions of a thing disappear when a table merges: there the things are counted, below
        let lost = if s.merges { keys && n("before__") + n("at__") <= n("older__") + n("same__") && n("keys__") != had.before } else { n("older__") != had.before || n("same__") < had.at };
        // a row that is changed or loaded once more has a new arrival: all rows of now stand against all of then; where rows merge, only things can be counted
        let all = n("before__") + n("at__");
        if keys || !s.merges || all == 0 {
            let (now, then) = if keys { (n("keys__"), had.before) } else { (all, had.before + had.at) };
            out.fewer(s, now, then);
        }
        if !lost && n("same__") == had.at && !had.print.is_empty() && marked(s, "").trim_end_matches(' ') == had.print.split_once(' ').map_or("", |p| p.0) && marked(s, &text("again__")) != had.print {
            out.behind.insert(s.name.clone());
            out.lines.push(format!("note: rows of {} that were already processed say something else now, and kept their `{a}`", s.name));
        }
        if lost {
            out.behind(s, if keys { (n("keys__"), had.before) } else { (n("older__") + n("same__"), had.before + had.at) });
        }
    }
    out
}

/// The fingerprint of rows belongs to these columns.
fn marked(s: &Source, sum: &str) -> String {
    let cols = s.columns.iter().map(|c| format!("{}:{}", c.name, c.ty)).collect::<Vec<_>>().join(",");
    format!("{:x} {sum}", cols.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3)))
}

impl Arrived {
    /// Rows go away one by one, not all at once.
    fn fewer(&mut self, s: &Source, now: u64, then: u64) {
        if then > 0 && now == 0 {
            self.lines.push(format!("stopped: {} is empty: the last run saw {then} rows", s.name));
            self.stop = true;
        } else if then >= now + 10 && now * 10 < then * 9 {
            self.lines.push(format!("stopped: {} has lost {} of the {then} rows that the last run saw", s.name, then - now));
            self.stop = true;
        }
    }

    fn behind(&mut self, s: &Source, counts: (u64, u64)) {
        self.behind.insert(s.name.clone());
        self.lines.push(format!("note: {} got or lost rows behind the newest `{}` that was already processed", s.name, s.arrives.clone().unwrap_or_default()));
        self.lines.push(format!("    row_count {} · row_count_then {}", counts.0, counts.1));
    }

    /// The same as conditions.
    pub fn news(&self, g: &Gen, m: &Memory) -> BTreeMap<String, News> {
        let mut out = BTreeMap::new();
        for s in g.p.sources.iter().filter(|s| s.arrives.is_some()) {
            let (a, end) = (q(s.arrives.as_ref().expect("filtered")), &self.ends[&s.name]);
            let had = had(m, s);
            let behind = self.behind.contains(&s.name);
            let bound = if end.upto.is_empty() { "false".to_string() } else { format!("{a} <= {}", g.arrival(s, &end.upto)) };
            let (older, same) = self.still[&s.name];
            // more rows with the very time of the last one: a date, or two loads in one moment
            let again = had.is_some_and(|h| if s.merges { same != h.at } else { same > h.at });
            let after = had.map(|h| format!("({a} {} {} AND {bound})", if again { ">=" } else { ">" }, g.arrival(s, &h.upto)));
            let all = m.distrust || behind || had.is_none();
            let newer = had.map_or(end.at, |h| {
                let total = if s.merges { u64::from(end.upto != h.upto) } else { (end.before + end.at).saturating_sub(older + same) };
                total + u64::from(again)
            });
            out.insert(
                s.name.clone(),
                News {
                    fresh: if all { format!("({bound})") } else { after.clone().expect("it had one") },
                    known: had.map(|h| format!("{a} <= {}{}", g.arrival(s, &h.upto), m.units.get(&s.name).map(|u| format!(" AND {a} > {}", g.arrival(s, u))).unwrap_or_default())),
                    quiet: newer == 0 && (had.is_none() || !all),
                    after,
                    bound,
                    behind,
                    count: newer,
                    mark: had.map(|h| h.upto.clone()).unwrap_or_default(),
                    upto: end.upto.clone(),
                },
            );
        }
        out
    }
}

/// Up to which arrival each source had been read: what an audit compares with.
pub fn as_of(g: &Gen, m: &Memory) -> BTreeMap<String, News> {
    let of = |s: &Source| Some((s.name.clone(), News { bound: format!("{} <= {}", q(s.arrives.as_ref()?), g.arrival(s, &had(m, s)?.upto)), ..News::default() }));
    g.p.sources.iter().filter_map(of).collect()
}

/// Rows of a source as this run sees them.
fn source(g: &Gen, s: &Source) -> String {
    g.news.get(&s.name).map_or(s.name.clone(), |n| format!("(SELECT * FROM {} WHERE {}) AS s__", s.name, n.bound))
}

/// The same without the versions that a table still has to throw away.
fn newest(g: &Gen, s: &Source) -> String {
    let last = if s.merges { g.d.stored(&s.name) } else { s.name.clone() };
    g.news.get(&s.name).map_or(last.clone(), |n| format!("(SELECT * FROM {last} WHERE {}) AS s__", n.bound))
}

/// Values that are not there although the description promises them; and nothing that is written in another way than it says.
fn empty(columns: &[Column], d: Db) -> Vec<(String, String)> {
    let text = |c: &Column| d.maybe_text(&q(&c.name));
    let mut out = vec![];
    let mut ask = |some: Vec<&Column>, words: &dyn Fn(&str) -> String, cond: &dyn Fn(&Column) -> String| {
        if !some.is_empty() {
            out.push((words(&some.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")), some.into_iter().map(cond).collect::<Vec<_>>().join(" OR ")));
        }
    };
    ask(columns.iter().filter(|c| !c.optional).collect(), &|_| "has empty values where the description promises one".into(), &|c| if c.ty == "text" { format!("coalesce({}, '') = ''", text(c)) } else { format!("{} IS NULL", q(&c.name)) });
    // two ways to say nothing fall into two groups, and only one of them is read as it was meant
    ask(columns.iter().filter(|c| c.blank && !c.null).collect(), &|n| format!("has NULL in a column that says only `or ''`: {n}. If that is missing too: `or null or ''`"), &|c| format!("{} IS NULL", q(&c.name)));
    ask(columns.iter().filter(|c| c.ty == "text" && c.null && !c.blank && listed(c).is_none()).collect(), &|n| format!("has an empty text in a column that says only `or null`: {n}. If that is missing too: `or null or ''`"), &|c| format!("{} = ''", text(c)));
    out
}

pub fn checks<'a>(g: &Gen<'a>, plan: &Plan<'a>, m: &Memory, ends: &BTreeMap<String, End>) -> Result<Vec<Check>> {
    let mut out = vec![];
    let quiet = |s: &String| g.news.get(s).is_some_and(|n| n.quiet);
    // what a text reads is read by the program: its promises count as well
    let mut inside: BTreeSet<String> = g.p.entities.iter().filter_map(|e| if let From::Sql { own, .. } = &e.from { Some(crate::world::sources_inside(g.p, own)) } else { None }).flatten().collect();
    inside.extend(g.p.objects.iter().flat_map(|o| o.reads.iter().chain(o.follows.iter().map(|f| &f.0)).cloned()));
    let now = g.moment(&g.p.now);
    // whoever reads the clock once has done this already
    if let Some((t, c)) = &g.p.clock {
        out.push(Check {
            name: format!("{t}.{c} is the clock of this program: it must hold one time"),
            sql: format!("SELECT count(*) AS {} FROM {t} WHERE {} IS NOT NULL HAVING count(*) <> 1", ours("times", [c].into_iter()), q(c)),
            stops: true,
            ..Check::default()
        });
    }
    for (source, col, day) in crate::world::days_asked(g.p) {
        let Some((is, sql)) = g.d.too_far(&day, &crate::native::without_quotes(&source), &col) else { continue };
        out.push(Check { name: format!("{source}.{col} is {is}, and it is compared with {day}: the source keeps another day in its place"), sql, stops: true, ..Check::default() });
    }
    for (i, s) in g.p.sources.iter().enumerate() {
        let entities: Vec<&Entity> = g.p.entities.iter().filter(|e| matches!(&e.from, From::Source { name, .. } if *name == s.name)).collect();
        if entities.is_empty() && !inside.contains(&s.name) {
            continue;
        }
        if quiet(&s.name) {
            out.extend(crate::habit::silence(g, s, i, &now));
            continue;
        }
        let news = g.news.get(&s.name);
        let fresh = news.map_or("true".into(), |n| n.fresh.clone());
        let mut check = |name: String, sql: String| out.push(Check { name, sql, stops: true, ..Check::default() });
        let own = |word: &str| ours(word, s.columns.iter().map(|c| &c.name));
        let (row_count, mid, lo, hi, n) = (own("row_count"), own("mid"), own("lo"), own("hi"), own("n"));
        // a closed list is closed
        for c in s.columns.iter() {
            let Some(values) = listed(c) else { continue };
            check(
                format!("{}.{} has a value that nobody has described (known: {})", s.name, c.name, values.join(", ")),
                format!("SELECT {0} AS {3}, count(*) AS {row_count} FROM {1} WHERE {fresh} AND {0} NOT IN ({2}) GROUP BY {0} ORDER BY {row_count} DESC LIMIT 5", q(&c.name), s.name, values.iter().map(|v| g.d.text(v)).collect::<Vec<_>>().join(", "), besides("value", &s.columns, &c.name)),
            );
        }
        if !g.p.lenient {
            if !g.p.unsaid {
                out.push(crate::first::unnamed(g, s));
            }
            out.extend(crate::first::others(g, s));
            out.extend(crate::first::odd(g, s, &entities));
        }
        let mut check = |name: String, sql: String| out.push(Check { name, sql, stops: true, ..Check::default() });
        for (words, any) in empty(&s.columns, g.d) {
            check(format!("{} {words}", s.name), format!("SELECT * FROM {} WHERE {fresh} AND ({any}) LIMIT 3", s.name));
        }
        for e in &entities {
            let From::Source { latest, .. } = &e.from else { continue };
            let keys: Vec<String> = e.key.iter().map(|k| q(k)).collect();
            let key = keys.join(", ");
            let nulls = e.key.iter().any(|k| g.nullable(&at(e.span, &[k]), e));
            // `or null means 0`: nothing and 0 are one thing
            let read = g.key_columns(e);
            let among = if news.is_some() { format!("WHERE {}", g.d.among(&keys, &format!("(SELECT {read} FROM {} WHERE {fresh})", s.name), nulls)) } else { String::new() };
            let known: Vec<String> = s.columns.iter().filter(|c| !e.key.contains(&c.name)).map(|c| q(&c.name)).collect();
            let source = |g: &Gen, s: &Source| if read == key { source(g, s) } else { format!("(SELECT {}, {read} FROM {}) AS r__", g.d.all_but(&key, &known), source(g, s)) };
            let rest: Vec<String> = s.columns.iter().filter(|c| !e.key.contains(&c.name) && Some(&c.name) != s.arrives.as_ref()).map(|c| q(&c.name)).collect();
            match latest {
                // two versions with one time: which of them is valid?
                Some(v) => {
                    let differ = if rest.is_empty() { "1".to_string() } else { g.d.hash(&rest) };
                    check(
                        format!("two different rows of {} claim to be the latest of one {}", s.name, e.name),
                        format!("SELECT {key}, {0} AS {2}, count(*) AS {row_count} FROM {1} {among} GROUP BY {key}, {0} HAVING count(DISTINCT {differ}) > 1 LIMIT 5", q(v), source(g, s), besides("version", &s.columns, v)),
                    );
                }
                None => check(format!("{} has several rows for one {}", s.name, e.name), format!("SELECT {key}, count(*) AS {row_count} FROM {} {among} GROUP BY {key} HAVING count(*) > 1 LIMIT 5", source(g, s))),
            }
        }
        entities.iter().for_each(|e| out.extend(crate::habit::alike(g, s, e)));
        let mut check = |name: String, sql: String| out.push(Check { name, sql, stops: true, ..Check::default() });
        // it is one row for each key, whether a thing is made of it or only a text reads it
        if entities.is_empty() && !s.key.is_empty() {
            let key = s.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ");
            let among = if news.is_some() { format!("WHERE {}", g.d.among(&s.key.iter().map(|k| q(k)).collect::<Vec<_>>(), &format!("(SELECT {key} FROM {} WHERE {fresh})", s.name), true)) } else { String::new() };
            check(format!("{} has several rows for one ({})", s.name, s.key.join(", ")), format!("SELECT {key}, count(*) AS {row_count} FROM {} {among} GROUP BY {key} HAVING count(*) > 1 LIMIT 5", newest(g, s)));
        }
        // one of these in a sum and the sum is nothing
        for c in s.columns.iter().filter(|c| c.ty == "float") {
            check(format!("{}.{} holds something that is no number (nan or infinity)", s.name, c.name), format!("SELECT count(*) AS {row_count} FROM {} WHERE {fresh} AND ({}) HAVING count(*) > 0", s.name, g.d.no_number(&q(&c.name))));
        }
        // a silent change of the unit moves the whole level: euros to cents, thousands to units
        if let Some((after, known)) = news.and_then(|n| n.after.clone().zip(n.known.clone())) {
            let a = q(s.arrives.as_ref().expect("it has news"));
            // each load as a run first saw it is judged for itself: later good rows must not hide a bad load that was stopped
            let stops: Vec<&String> = m.stopped.iter().filter(|(n, _)| *n == s.name).map(|(_, b)| b).collect();
            let batch = if stops.is_empty() { "0".to_string() } else { format!("CASE {} ELSE {} END", stops.iter().enumerate().map(|(i, b)| format!("WHEN {a} <= {} THEN {i}", g.arrival(s, b))).collect::<Vec<_>>().join(" "), stops.len()) };
            out.extend(crate::habit::habits(g, s, &entities, i, &batch));
            for c in s.columns.iter().filter(|c| matches!(c.ty.as_str(), "int" | "decimal" | "float")) {
                let Some(u) = &c.unit else { continue };
                let split: Vec<String> = u.over.iter().chain(&u.under).filter(|n| s.columns.iter().any(|k| k.name == **n)).map(|n| q(n)).collect();
                let cols: String = split.iter().map(|k| format!("{k}, ")).collect();
                let on = if split.is_empty() { "ON true".to_string() } else { format!("USING ({})", split.join(", ")) };
                let v = q(&c.name);
                let number = format!("abs(CAST({v} AS {}))", g.d.type_name(Ty::Float));
                let median = g.d.median(&number);
                let group = if split.is_empty() { String::new() } else { format!(" GROUP BY {}", split.join(", ")) };
                out.push(Check {
                    name: format!("{}.{} jumped: did its unit change at the source?", s.name, c.name),
                    sql: format!(
                        "SELECT {cols}h.{mid} AS {1}, f.{mid} AS {2}, f.{n} AS {3} FROM (SELECT {cols}{batch} AS batch__, {median} AS {mid}, min({number}) AS {lo}, max({number}) AS {hi}, count(*) AS {n} FROM {0} WHERE {after} AND {v} <> 0 GROUP BY {cols}batch__) AS f \
                         JOIN (SELECT {cols}{median} AS {mid}, min({number}) AS {lo}, max({number}) AS {hi}, count(*) AS {n} FROM (SELECT {cols}{v} FROM {0} WHERE {known} AND {v} <> 0 ORDER BY {a} DESC LIMIT 100000) AS l{group}) AS h {on} \
                         WHERE f.{n} >= 3 AND h.{n} >= 20 AND (f.{mid} > 20 * h.{mid} OR f.{mid} < h.{mid} / 20) AND (f.{n} >= 10 OR f.{lo} > h.{hi} OR f.{hi} < h.{lo}) ORDER BY {3} DESC LIMIT 5",
                        s.name,
                        own("median_so_far"),
                        own("median_now"),
                        own("new_rows")
                    ),
                    stops: true,
                    unit_of: Some(s.name.clone()),
                    ..Check::default()
                });
            }
        }
        // old versions disappear when the engine likes: count things, not rows
        if let (Some((e, node)), Some(had), Some(n)) = (g.whole_source(&s.name), m.seen.get(&s.name), news.filter(|n| !n.behind && !m.distrust)) {
            let keys: Vec<String> = e.key.iter().map(|k| q(k)).collect();
            let known = e.key.iter().map(|k| q(&g.column(node, &at(e.span, &[k])))).collect::<Vec<_>>().join(", ");
            let nulls = e.key.iter().any(|k| g.nullable(&at(e.span, &[k]), e));
            let keys: Vec<String> = keys.iter().zip(g.key_read(e)).map(|(_, r)| r).collect();
            let (is, expected) = (own("key_count"), own("expected"));
            out.push(Check {
                name: format!("{} got or lost a {} behind the newest `{}` that was already processed", s.name, e.name, s.arrives.clone().unwrap_or_default()),
                sql: format!(
                    "SELECT {} AS {is}, {} + {} AS {expected} FROM {} WHERE {} AND NOT ({}) HAVING {is} <> {expected}",
                    ends[&s.name].before,
                    had.before,
                    g.d.count_keys(&keys.join(", ")),
                    s.name,
                    n.fresh,
                    g.d.among(&keys, &format!("(SELECT {known} FROM {})", g.d.stored(&node.table)), nulls)
                ),
                again: Some(s.name.clone()),
                ..Check::default()
            });
        }
    }
    // a word for what is missing that somebody also writes
    for (source, col, word) in crate::world::words_for_missing(g.p).into_iter().filter(|w| !quiet(&w.0)) {
        let fresh = g.news.get(&source).map_or("true".into(), |n| n.fresh.clone());
        out.push(Check {
            name: format!("{source}.{col} holds '{word}' itself, the word that `else '{word}'` uses for what is missing"),
            sql: format!("SELECT count(*) AS {} FROM {source} WHERE {fresh} AND {} = {} HAVING count(*) > 0", ours("row_count", g.p.source(&source).iter().flat_map(|s| &s.columns).map(|c| &c.name)), q(&col), g.d.text(&word)),
            ..Check::default()
        });
    }
    for e in &g.p.entities {
        let key: Vec<(String, X)> = e.key.iter().map(|k| (k.clone(), at(e.span, &[k]))).collect();
        let keys: Vec<String> = e.key.iter().map(|k| q(k)).collect();
        let k = keys.join(", ");
        let own = |word: &str| ours(word, e.key.iter());
        let (partner, written, fine, row_count) = (own("partner"), own("written"), own("fine"), own("row_count"));
        let nulls = e.key.iter().any(|k| g.nullable(&at(e.span, &[k]), e));
        // SQL promises a shape: nobody has read it, so its rows are looked at
        if let From::Sql { own, columns, .. } = &e.from {
            for (i, rows) in judged(g, plan, m, e, own)?.iter().enumerate() {
                let table = format!("judged_{}_{i}", e.name);
                let cols: Vec<String> = columns.iter().filter(|c| e.key.contains(&c.name) || !c.optional || c.values.is_some() || c.blank || c.ty == "text").map(|c| q(&c.name)).collect();
                let before = format!("{}\nSELECT {} FROM {rows} AS s__;\n", g.d.temp(&table), cols.join(", "));
                let mut check = |name: String, sql: String| out.push(Check { name, sql, stops: true, ..Check::default() });
                check(format!("the SQL of `{0}` gives several rows for one {0}", e.name), format!("SELECT {k}, count(*) AS {row_count} FROM {table} GROUP BY {k} HAVING count(*) > 1 LIMIT 5"));
                for (words, any) in empty(columns, g.d) {
                    check(format!("the SQL of `{}` {words}", e.name), format!("SELECT * FROM {table} WHERE {any} LIMIT 3"));
                }
                for c in columns {
                    let Some(values) = listed(c) else { continue };
                    check(
                        format!("the SQL of `{}` gives a `{}` that nobody has described (known: {})", e.name, c.name, values.join(", ")),
                        format!("SELECT {0} AS value, count(*) AS {2} FROM {table} WHERE {0} NOT IN ({1}) GROUP BY {0} ORDER BY {2} DESC LIMIT 5", q(&c.name), values.iter().map(|v| g.d.text(v)).collect::<Vec<_>>().join(", "), ours("row_count", [&c.name].into_iter())),
                    );
                }
                let first = out.iter().position(|c| c.sql.contains(&format!(" FROM {table} "))).expect("just made");
                out[first].before = before;
            }
        }
        // a rule is asked about rows for which something arrived, their partners included; and about all rows if nobody knows which those are
        let some_rows = |value: (&str, X), more: Option<(&str, X)>, wrong: &str| -> Option<String> {
            let mut touched = BTreeSet::new();
            crate::world::touched(g.p, e, &value.1, &mut BTreeSet::new(), &mut touched);
            let sources = crate::world::sources_of(g.p, &touched);
            let clock = g.info(&value.1, e).is_ok_and(|i| i.clock);
            if !clock && !sources.is_empty() && sources.iter().all(quiet) {
                return None;
            }
            let mut need = key.clone();
            need.push((value.0.to_string(), value.1.clone()));
            let shown = more.as_ref().map(|m| format!(", {}", m.0)).unwrap_or_default();
            need.extend(more.map(|m| (m.0.to_string(), m.1)));
            let sql = format!("SELECT {k}{shown} FROM ({}) AS r WHERE {wrong}", g.bare().rows(e, &need, None).ok()?);
            let behind = clock || sources.iter().any(|s| g.news.get(s).is_some_and(|n| n.behind));
            let some = if behind { None } else { g.arrived(e, std::slice::from_ref(&value.1), &mut BTreeSet::new()) };
            Some(match some {
                Some(new) => format!("SELECT * FROM ({sql}) AS v WHERE {}", g.d.among(&keys, &format!("({new})"), nulls)),
                None => format!("SELECT * FROM ({sql}) AS v"),
            })
        };
        let ask = |value: (&str, X), wrong: &str| some_rows(value, None, wrong).map(|sql| format!("{sql} LIMIT 5"));
        // nobody is found, and somebody is there who is written almost like that
        for l in e.links.iter().filter(|l| matches!(l.absent, Absent::Missing | Absent::Wait) && l.as_of.is_none() && matches!(e.from, From::Source { .. })) {
            let to = g.entity(&l.to);
            let [key] = &to.key[..] else { continue };
            let theirs = at(to.span, &[key]);
            if !g.info(&theirs, to).is_ok_and(|i| i.ty == Ty::Text) {
                continue;
            }
            let points = l.on.first().cloned().unwrap_or(at(l.span, &[key]));
            if let Some(alone) = some_rows((&partner, at(e.span, &[&l.name, key])), Some((&written, points)), &format!("{partner} IS NULL AND {written} IS NOT NULL"))
                && let Ok(others) = g.bare().rows(to, &[("spelled".into(), theirs)], None)
            {
                out.push(Check {
                    name: format!("a {} finds no {}, although one is there that is written almost the same", e.name, l.name),
                    sql: format!(
                        "SELECT {written}, min(spelled) AS there_is, count(*) AS row_count FROM (SELECT {written}, {} AS bare__ FROM ({alone}) AS a) AS w JOIN (SELECT spelled, {} AS bare__ FROM ({others}) AS o WHERE spelled IS NOT NULL) AS p USING (bare__) WHERE bare__ <> '' GROUP BY {written} ORDER BY row_count DESC, {written} LIMIT 3",
                        g.d.bare_key(&written),
                        g.d.bare_key("spelled")
                    ),
                    ..Check::default()
                });
            }
        }
        for l in e.links.iter().filter(|l| l.absent == Absent::Never && !matches!(&e.from, From::Pair { a, b, .. } if l.name == *a || l.name == *b)) {
            if let Some(sql) = ask((&partner, at(e.span, &[&l.name, &g.entity(&l.to).key[0]])), &format!("{partner} IS NULL")) {
                out.push(Check { name: format!("a {} without its {} (the link has no `or ...`)", e.name, l.name), sql, stops: true, ..Check::default() });
            }
        }
        // a whole without parts: its amount is in none of them
        for (c, name) in e.attrs.iter().filter_map(|a| split_of(&a.expr).map(|c| (c, &a.name))) {
            let Some(l) = first_name(&c.args[0]).and_then(|n| e.link(&n)) else { continue };
            let to = g.entity(&l.to);
            let X { e: E::Path(whole), span } = &c.args[0] else { continue };
            let mut touched = BTreeSet::new();
            crate::world::touched(g.p, e, &c.args[0], &mut BTreeSet::new(), &mut touched);
            if crate::world::sources_of(g.p, &touched).iter().all(quiet) {
                continue;
            }
            let parts = X { span: *span, e: E::Call(Box::new(Call { name: "count".into(), args: vec![X::path(&[&e.name, &e.key[0]], *span)], ..Call::default() })) };
            let need = vec![("whole".to_string(), X { span: *span, e: E::Path(whole[1..].to_vec()) }), ("parts".into(), parts), ("in_it".into(), to.counts.clone().unwrap_or(X { span: *span, e: E::Bool(true) }))];
            if let Ok(sql) = g.bare().rows(to, &need, None) {
                out.push(Check {
                    name: format!("{} without any {}: their `{}` is in no `{}.{name}`", to.name, e.name, whole.join("."), e.name),
                    sql: format!("SELECT count(*) AS row_count, sum(whole) AS amount FROM ({sql}) AS r WHERE in_it AND parts = 0 AND whole <> 0 HAVING count(*) > 0"),
                    ..Check::default()
                });
            }
        }
        for (x, words) in &e.requires {
            if let Some(sql) = ask((&fine, x.clone()), &format!("NOT coalesce({fine}, false)")) {
                out.push(Check { name: words.clone().unwrap_or(format!("a {} breaks `require {}`", e.name, crate::show::show(x))), sql, stops: true, ..Check::default() });
            }
        }
    }
    Ok(out)
}

fn split_of(x: &X) -> Option<&Call> {
    match &x.e {
        E::Call(c) if c.name == "split" => Some(c),
        _ => x.parts().into_iter().find_map(split_of),
    }
}

/// One script for all checks; every violation carries the number of its check.
pub fn script(checks: &[Check]) -> String {
    checks.iter().enumerate().map(|(i, c)| format!("{}SELECT {i} AS check_no__, * FROM ({}) AS c;\n", c.before, c.sql)).collect()
}

/// The checks that found something, and the words for them.
pub fn report<'a>(checks: &'a [Check], rows: &[Value]) -> (Vec<&'a Check>, Vec<String>) {
    let mut lines = vec![];
    let mut found = vec![];
    for (i, c) in checks.iter().enumerate() {
        let mine: Vec<&Value> = rows.iter().filter(|r| r["check_no__"] == i).collect();
        if mine.is_empty() {
            continue;
        }
        found.push(c);
        lines.push(format!("{}: {}", if c.stops { "stopped" } else { "note" }, c.name));
        for r in mine {
            let mut r = r.clone();
            if let Some(o) = r.as_object_mut() {
                o.remove("check_no__");
                lines.push(format!("    {}", o.iter().map(|(k, v)| format!("{k} {}", v.as_str().map_or(v.to_string(), str::to_string))).collect::<Vec<_>>().join(" · ")));
            }
        }
    }
    (found, lines)
}

/// Our word for what this column holds; the column itself may be called so.
fn besides(word: &str, columns: &[Column], itself: &str) -> String {
    ours(word, columns.iter().map(|c| &c.name).filter(|n| *n != itself))
}

/// All values that a column may have. With `or other` nobody promises that there are no more.
fn listed(c: &Column) -> Option<Vec<String>> {
    c.values.iter().filter(|_| !c.open).map(|v| v.iter().cloned().chain(c.blank.then(String::new)).collect()).next()
}
