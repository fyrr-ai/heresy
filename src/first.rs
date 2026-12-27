//! What somebody should have seen before other people read a table. The compiler does not know whether it is right. It shows what in it
//! could mean that something was left out: columns that nobody speaks of, a rule that lets nothing through, a table that ends too early.

use crate::ast::*;
use crate::check::{Checker, Found, way};
use crate::decide::{MARKS, SORTS, filters};
use crate::fault::Result;
use crate::guard::Check;
use crate::inside::Words;
use crate::show::show;
use crate::sql::{Gen, ours, q};

/// So many of the last rows of a source are looked at.
const LAST: u32 = 20_000;
/// A column with at most so many values splits the rows into sorts.
const SORT: u32 = 12;
/// Smaller tables say little.
const SOME: u32 = 50;

/// Columns of a source that the program does not name, and that look as if they decide which rows count. Whoever makes the first table of
/// a source has to say what they are; one that comes later is told.
pub fn unnamed(g: &Gen, s: &Source) -> Check {
    let d = g.d;
    let first = g.news.get(&s.name).is_none_or(|n| n.known.is_none());
    let named = s.columns.iter().map(|c| &c.name).chain(s.ignores.iter().map(|i| &i.0)).map(|n| g.d.text(n)).collect::<Vec<_>>().join(", ");
    let table = g.d.text(&crate::native::without_quotes(&s.name));
    let all = d.columns_besides(&table, &named);
    let word = d.snake_case("c.col");
    let marked = d.matches(&word, &format!("(^|[^a-z0-9])({})([^a-z0-9]|$)|^[^a-z0-9]*(is|has)[^a-z0-9]|(^|[^a-z0-9])({})$", MARKS.join("|"), SORTS.join("|")));
    if !first {
        let marked = format!("({marked} OR {})", d.flag_type("c.ty"));
        return Check { name: format!("{} has a new column that looks as if it decides which rows count: use it, or say `ignores ... because '...'`", s.name), sql: format!("SELECT c.col AS \"column\", c.ty AS \"type\" FROM ({all}) AS c WHERE {marked} ORDER BY c.col LIMIT 20"), ..Check::default() };
    }
    let last = s.arrives.as_ref().map(|a| format!(" ORDER BY {}", g.d.sorted(&q(a), true))).unwrap_or_default();
    let rows = format!("(SELECT * FROM {}{last} LIMIT {LAST})", s.name);
    let values = d.values_of_columns(&rows);
    // a word, a flag, a number of a list: no moment, no amount, no name of another thing
    let plain = format!("{} AND ({} OR NOT {})", d.plain_type("c.ty"), d.matches(&word, "currency"), d.matches(&word, "(^|[^a-z0-9])id$"));
    Check {
        name: format!("{} has columns that the program does not name, and they look as if they decide which rows count: use them, or say `ignores ... because '...'`", s.name),
        sql: format!(
            "SELECT c.col AS \"column\", c.ty AS \"type\", coalesce(v.top__, 'nothing') AS holds FROM ({all}) AS c LEFT JOIN ({values}) AS v ON v.col = c.col \
             WHERE {marked} OR coalesce(v.vals__, 0) BETWEEN 2 AND {SORT} AND coalesce(v.rows__, 0) >= {SOME} AND {plain} ORDER BY CASE WHEN {marked} THEN 0 ELSE 1 END, c.col LIMIT 40"
        ),
        stops: true,
        ..Check::default()
    }
}

/// Values of an open list that nobody has listed: all of them when the source is seen for the first time, then those that never were there.
/// If the program asks for the column, and there are only a few of them, whoever makes the first table has to list them, and to say what each
/// of them is.
pub fn others(g: &Gen, s: &Source) -> Vec<Check> {
    let news = g.news.get(&s.name);
    let fresh = news.map_or("true".into(), |n| n.fresh.clone());
    let first = !g.p.unsaid && news.is_none_or(|n| n.known.is_none());
    let used = crate::world::used(g.p);
    let of = |c: &Column| -> Vec<Check> {
        let (n, Some(values)) = (q(&c.name), c.values.as_ref().filter(|_| c.open)) else { return vec![] };
        let never = news.and_then(|n| n.known.clone()).map(|k| format!(" AND {n} NOT IN (SELECT {n} FROM {} WHERE {k} AND {n} IS NOT NULL)", s.name)).unwrap_or_default();
        let sql = listed(
            g,
            &format!(
                "SELECT {n} AS v__, count(*) AS n__, row_number() OVER (ORDER BY count(*) DESC, {n}) AS r__, count(*) OVER () AS u__ FROM {} WHERE {fresh} AND {n} IS NOT NULL AND {n} <> '' AND {n} NOT IN ({}){never} GROUP BY {n}",
                s.name,
                values.iter().map(|v| g.d.text(v)).collect::<Vec<_>>().join(", ")
            ),
        );
        let note = format!("{}.{} has values that are not listed: every rule takes them for `other`", s.name, c.name);
        if !first || !used.contains(&(s.name.clone(), c.name.clone())) {
            return vec![Check { name: note, sql, ..Check::default() }];
        }
        let some = |cond: &str| format!("SELECT found, how_many FROM ({sql}) AS l__ WHERE how_many {cond}");
        let stop = format!("{}.{} has values that nobody has listed, and the program asks for this column: list them, and say what each of them is", s.name, c.name);
        vec![Check { name: stop, sql: some(&format!("<= {SORT}")), stops: true, ..Check::default() }, Check { name: note, sql: some(&format!("> {SORT}")), ..Check::default() }]
    };
    s.columns.iter().flat_map(of).collect()
}

/// So many values of a column that is only asked whether it is there.
const TOP: usize = 12;

/// `'CANCELLED' (20), 'late' (10), and 3 other values`, out of rows with a value, how often it is there, its place, and how many values there are.
fn listed(g: &Gen, counted: &str) -> String {
    let text = |x: &str| g.d.as_text(x);
    let some = g.d.joined(&format!("concat(left(v__, 60), ' (', {}, ')')", text("n__")), "r__");
    format!("SELECT concat({some}, CASE WHEN max(u__) > {TOP} THEN concat({}, {}, {}) ELSE '' END) AS found, max(u__) AS how_many FROM ({counted}) AS a WHERE r__ <= {TOP} HAVING count(*) > 0", g.d.text(", and "), text(&format!("max(u__) - {TOP}")), g.d.text(" other values"))
}

/// `x is null`, `x is not null`
fn presence<'x>(x: &'x X, out: &mut Vec<&'x X>) {
    if let E::IsNull(a, _) = &x.e {
        out.push(a);
    }
    x.parts().into_iter().for_each(|p| presence(p, out));
}

/// The column that a name leads to, and whose it is.
fn column_behind<'a>(g: &Gen<'a>, e: &'a Entity, x: &X) -> Option<(&'a Entity, &'a Column)> {
    let E::Path(p) = &x.e else { return None };
    let mut home = e;
    for i in 0..p.len() {
        match way(g.p, home, &p[i..])? {
            Found::Column(c) => return Some((home, c)),
            Found::Link(l) => home = g.p.entity(&l.to)?,
            Found::Attr(_) => return None,
        }
    }
    None
}

/// `a else b`, with the columns of a row on both sides.
fn choices<'x>(x: &'x X, out: &mut Vec<(&'x X, &'x X)>) {
    if let E::Else(a, b) = &x.e
        && b.of_rows()
    {
        out.push((a, b));
    }
    x.parts().into_iter().for_each(|p| choices(p, out));
}

/// `case when a then ... when b then ...`: the conditions of each, in their order.
fn cases<'x>(x: &'x X, out: &mut Vec<Vec<&'x X>>) {
    if let E::Case(whens, _) = &x.e
        && whens.iter().all(|(c, _)| c.of_rows())
    {
        out.push(whens.iter().map(|w| &w.0).collect());
    }
    x.parts().into_iter().for_each(|p| cases(p, out));
}

/// Without the parentheses around all of it.
fn bare(x: &X) -> String {
    let s = show(x);
    if matches!(x.e, E::Bin(..)) { s.strip_prefix('(').and_then(|s| s.strip_suffix(')')).map(str::to_string).unwrap_or(s) } else { s }
}

/// `least(40, x)`: the whole, the number, and what it is a limit of.
fn limits<'x>(x: &'x X, out: &mut Vec<(&'x X, &'x str, Vec<&'x X>)>) {
    if let E::Call(c) = &x.e
        && matches!(c.name.as_str(), "least" | "greatest")
        && let (n, rest) = c.args.iter().partition::<Vec<&X>, _>(|a| matches!(a.e, E::Num(_)))
        && let [X { e: E::Num(n), .. }] = &n[..]
        && n.parse::<f64>().is_ok_and(|n| n > 1.0)
        && !rest.is_empty()
        && rest.iter().all(|r| r.of_rows())
    {
        out.push((x, n, rest));
    }
    x.parts().into_iter().for_each(|p| limits(p, out));
}

/// The first look at new tables: lines of text (`says`), in their order.
/// `table`: where the rows of an output are; without it they are computed here.
pub fn look<'a>(g: &Gen<'a>, outs: &[&'a Output], table: &dyn Fn(&Output) -> Option<String>) -> Result<String> {
    let text = |x: &str| g.d.as_text(x);
    let of = |cond: &str| format!("sum(CASE WHEN {cond} THEN 1 ELSE 0 END)");
    let mut s = String::new();
    let mut lines: Vec<String> = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let mut things: Vec<&'a Entity> = vec![];
    for (i, o) in outs.iter().enumerate() {
        let bare = g.bare();
        let asked = bare.question(&o.question, None)?;
        let t = match table(o) {
            Some(t) => t,
            None => {
                let t = format!("look_{i}__");
                s += &format!("{}\n{};\n", g.d.temp(&t), asked.sql);
                t
            }
        };
        let mut say = |sql: String| lines.push(sql);
        let day = Checker::time_dim(&o.question).and_then(|(n, _)| asked.dims.get(n).map(|c| (n, c.clone())));
        let name = &o.name;
        let line = |words: &[&str]| format!("concat({})", words.join(", "));
        let w = |t: &str| g.d.text(t);
        let (from, to) = day.as_ref().map_or((None, None), |(_, c)| (Some(text(&format!("min({})", q(c)))), Some(text(&format!("max({})", q(c))))));
        let ends = from.zip(to).map(|(a, b)| format!(", {}, coalesce({a}, '?'), {}, coalesce({b}, '?')", w(", from "), w(" to "))).unwrap_or_default();
        say(format!("SELECT CASE WHEN count(*) = 0 THEN {} ELSE concat({}, {}, {}{ends}) END AS says FROM {t}", w(&format!("{name} has no rows")), w(&format!("{name}: ")), text("count(*)"), w(" rows")));
        // where it ends, and where the rows end that it is made of
        let columns: Vec<&String> = asked.dims.iter().chain(&asked.numbers).collect();
        if let Some((n, c)) = &day {
            let homes = bare.types.borrow().all_homes(&o.question);
            let word = &o.question.by[*n].expr;
            for e in homes.iter().filter_map(|h| g.p.entity(h)) {
                let on = bare.types.borrow().place(word, e, None);
                if let Ok(rows) = on.and_then(|on| g.bare().rows(e, &[("on__".into(), on)], None)) {
                    say(format!(
                        "SELECT {} AS says FROM (SELECT max({c}) AS end__ FROM {t}) AS a CROSS JOIN (SELECT max(on__) AS last__ FROM ({rows}) AS r) AS b WHERE end__ < last__",
                        line(&[&w(&format!("    it ends with ")), &text("end__"), &w(&format!(", and the last {} is of ", e.name)), &text("last__")]),
                        c = q(c)
                    ));
                }
            }
        }
        for c in columns.iter().filter(|c| day.as_ref().is_none_or(|d| d.1 != ***c)) {
            let v = q(c);
            let empty = format!("({v} IS NULL OR {} = '')", text(&v));
            say(format!("SELECT {} AS says FROM (SELECT count(*) AS n__, {} AS e__ FROM {t}) AS a WHERE e__ > 0", line(&[&w(&format!("    {c} is empty in ")), &text("e__"), &w(" of "), &text("n__"), &w(" rows")]), of(&empty)));
            say(format!("SELECT {} AS says FROM (SELECT count(*) AS n__, min({v}) AS v__, count(DISTINCT {v}) AS u__, {} AS e__ FROM {t}) AS a WHERE n__ >= 10 AND u__ = 1 AND e__ = 0", line(&[&w(&format!("    {c} is the same in all rows: ")), &text("v__")]), of(&empty)));
            // empty for one whole sort of rows, and hardly ever else
            for k in sorts(g, o, &asked.dims, &asked.numbers).iter().filter(|k| k != c) {
                let k_ = q(k);
                say(format!(
                    "SELECT {} AS says FROM (SELECT {} AS v__, count(*) AS n__, {} AS e__, sum(count(*)) OVER () AS nn__, sum({}) OVER () AS ee__ FROM {t} GROUP BY {k_}) AS a WHERE n__ >= 10 AND e__ = n__ AND nn__ - n__ >= 10 AND (ee__ - e__) * 20 <= nn__ - n__",
                    line(&[&w(&format!("    {c} is empty wherever {k} is ")), "coalesce(v__, 'empty')", &w(", and hardly ever else")]),
                    text(&k_),
                    of(&empty),
                    of(&empty)
                ));
            }
        }
        // a name that follows from the others, except where it splits them
        if o.question.each.is_none() {
            for d in asked.dims.iter().filter(|d| day.as_ref().is_none_or(|t| t.1 != **d)) {
                let rest: Vec<String> = asked.dims.iter().filter(|o| *o != d).map(|o| q(o)).collect();
                if rest.is_empty() {
                    continue;
                }
                say(format!(
                    "SELECT {} AS says FROM (SELECT count(*) AS n__, {} AS m__ FROM (SELECT count(DISTINCT {}) AS u__ FROM {t} GROUP BY {}) AS a) AS b WHERE n__ >= {SOME} AND m__ > 0 AND m__ * 20 <= n__",
                    line(&[&w(&format!("    {d} almost always follows from the other names, and it splits ")), &text("m__"), &w(" of "), &text("n__"), &w(" groups into several rows")]),
                    of("u__ > 1"),
                    q(d),
                    rest.join(", ")
                ));
            }
        }
        let made_of = crate::contract::Uses::of(g.p, &o.question);
        things.extend(g.p.entities.iter().filter(|e| made_of.things.contains(&e.name) && seen.insert(e.name.clone())));
        // a condition that takes nothing, or everything
        for m in g.p.measures.iter().filter(|m| m.said() && made_of.all.contains(&(format!("each {}", m.entity), m.name.clone()))) {
            let Some(e) = g.p.entity(&m.entity) else { continue };
            if !seen.insert(format!("measure {}", m.name)) {
                continue;
            }
            let mut only = vec![];
            filters(&m.expr, &mut only);
            for f in only {
                let counts = e.counts.clone().unwrap_or(X { span: f.span, e: E::Bool(true) });
                if let Ok(rows) = g.bare().rows(e, &[("in__".into(), f.clone()), ("on__".into(), counts)], None) {
                    let words = format!("`{}` in `{}` takes ", show(f), m.name);
                    say(format!(
                        "SELECT concat({}, CASE WHEN m__ = 0 THEN 'none' ELSE 'all' END, {}, {}, {}) AS says FROM (SELECT count(*) AS n__, {} AS m__ FROM ({rows}) AS r WHERE on__) AS a WHERE n__ >= 10 AND (m__ = 0 OR m__ = n__)",
                        w(&format!("  {words}")),
                        w(" of "),
                        text("n__"),
                        w(&format!(" rows of {}", e.name)),
                        of("in__")
                    ));
                }
            }
        }
    }
    for e in things {
        let mut say = |sql: String| lines.push(sql);
        let w = |t: &str| g.d.text(t);
        // what the word `is ... where` leaves out
        if let From::Source { name, only: Some(x), .. } = &e.from
            && let Some(src) = g.p.source(name)
        {
            let bound = g.news.get(name).map_or("true".to_string(), |n| n.bound.clone());
            if let Ok(cond) = g.bare().plain(x, e) {
                say(format!(
                    "SELECT concat({}, {}, {}, {}, {}) AS says FROM (SELECT count(*) AS n__, {} AS m__ FROM {} WHERE {bound}) AS a WHERE n__ > 0",
                    w(&format!("  {}: `where {}` leaves out ", e.name, show(x))),
                    text("n__ - m__"),
                    w(" of "),
                    text("n__"),
                    w(&format!(" rows of {}", src.name)),
                    of(&cond),
                    src.name
                ));
            }
        }
        if let Some(c) = &e.counts
            && let Ok(rows) = g.bare().rows(e, &[("in__".into(), c.clone())], None)
        {
            say(format!("SELECT concat({}, {}, {}, {}, {}) AS says FROM (SELECT count(*) AS n__, {} AS m__ FROM ({rows}) AS r) AS a WHERE n__ > 0", w("  "), text("n__ - m__"), w(" of "), text("n__"), w(&format!(" rows of {} do not count", e.name)), of("in__")));
        }
        // `org_name is not null`: what is it that is there?
        let mut there: Vec<&X> = vec![];
        e.attrs.iter().map(|a| &a.expr).chain(&e.counts).for_each(|x| presence(x, &mut there));
        for m in g.p.measures.iter().filter(|m| m.said() && m.entity == e.name) {
            let mut only = vec![];
            filters(&m.expr, &mut only);
            only.into_iter().for_each(|x| presence(x, &mut there));
        }
        let mut told = std::collections::BTreeSet::new();
        for x in there {
            let Some((home, c)) = column_behind(g, e, x) else { continue };
            if c.ty != "text" || c.values.is_some() || home.key.contains(&c.name) || !told.insert(show(x)) {
                continue;
            }
            if let Ok(rows) = g.bare().rows(e, &[("v__".into(), x.clone())], None) {
                let counted = format!("SELECT v__, count(*) AS n__, row_number() OVER (ORDER BY count(*) DESC, v__) AS r__, count(*) OVER () AS u__ FROM ({rows}) AS r WHERE v__ IS NOT NULL AND v__ <> '' GROUP BY v__");
                let some = g.d.joined(&format!("concat(v__, ' (', {}, ')')", text("n__")), "r__");
                say(format!(
                    "SELECT concat({}, {some}, CASE WHEN max(u__) > {TOP} THEN concat({}, {}, {}) ELSE '' END) AS says FROM ({counted}) AS a WHERE r__ <= {TOP} AND u__ <= 200 HAVING count(*) > 0",
                    w(&format!("  {}: it is only asked whether `{}` is there; what is there: ", e.name, show(x))),
                    w(", and "),
                    text(&format!("max(u__) - {TOP}")),
                    w(" other values")
                ));
            }
        }
        let own = e.attrs.iter().map(|a| (&a.name, &a.expr)).chain(g.p.measures.iter().filter(|m| m.said() && m.entity == e.name).map(|m| (&m.name, &m.expr)));
        for (name, x) in own {
            let (mut all, mut far) = (vec![], vec![]);
            cases(x, &mut all);
            limits(x, &mut far);
            // a condition that no row meets was meant otherwise
            for whens in all {
                let columns: Vec<(String, X)> = whens.iter().enumerate().map(|(i, c)| (format!("c{i}__"), (*c).clone())).collect();
                let Ok(rows) = g.bare().rows(e, &columns, None) else { continue };
                let which = (0..whens.len()).map(|i| format!("WHEN c{i}__ THEN {}", i + 1)).collect::<Vec<_>>().join(" ");
                let each = (0..whens.len()).map(|i| format!("{} AS m{i}__", of(&format!("b__ = {}", i + 1)))).collect::<Vec<_>>().join(", ");
                let none = whens.iter().enumerate().map(|(i, c)| format!("CASE WHEN m{i}__ = 0 THEN {} ELSE '' END", w(&format!(", `when {}`", bare(c))))).collect::<Vec<_>>().join(", ");
                let some = (0..whens.len()).map(|i| format!("m{i}__ = 0")).collect::<Vec<_>>().join(" OR ");
                say(format!(
                    "SELECT concat({}, substring(concat({none}, ''), 3), {}, {}, ')') AS says FROM (SELECT count(*) AS n__, {each} FROM (SELECT CASE {which} ELSE 0 END AS b__ FROM ({rows}) AS r) AS s) AS a WHERE n__ >= 10 AND ({some})",
                    w(&format!("  {}.{name}: no row meets ", e.name)),
                    w(" (of "),
                    text("n__")
                ));
            }
            // a limit that nothing comes near may be one in another unit
            for (all, n, rest) in far {
                let columns: Vec<(String, X)> = rest.iter().enumerate().map(|(i, c)| (format!("v{i}__"), (*c).clone())).collect();
                let Ok(rows) = g.bare().rows(e, &columns, None) else { continue };
                let least = show(all).starts_with("least");
                let v = if rest.len() == 1 { "v0__".to_string() } else { format!("{}({})", if least { "least" } else { "greatest" }, (0..rest.len()).map(|i| format!("v{i}__")).collect::<Vec<_>>().join(", ")) };
                let (one, word, near) = if least { ("max", "highest", format!("v__ * 3 >= {n}")) } else { ("min", "lowest", format!("v__ <= 3 * {n}")) };
                say(format!(
                    "SELECT concat({}, {}, {}) AS says FROM (SELECT count(v__) AS n__, {} AS m__, {one}(v__) AS end__ FROM (SELECT {v} AS v__ FROM ({rows}) AS r) AS s) AS a WHERE n__ >= 10 AND m__ = 0",
                    w(&format!("  {}.{name}: nothing comes near the limit of `{}`: the {word} is ", e.name, show(all))),
                    text("end__"),
                    w(". Is it a limit in another unit?"),
                    of(&near)
                ));
            }
        }
        for a in e.attrs.iter().filter(|a| !a.name.starts_with('_')) {
            let mut both = vec![];
            choices(&a.expr, &mut both);
            for (one, two) in both {
                if let Ok(rows) = g.bare().rows(e, &[("a__".into(), one.clone()), ("b__".into(), two.clone())], None) {
                    say(format!(
                        "SELECT concat({}, {}, {}, {}, {}) AS says FROM (SELECT count(*) AS n__, {} AS m__ FROM ({rows}) AS r) AS a WHERE m__ > 0",
                        w(&format!("  {}.{}: in ", e.name, a.name)),
                        text("m__"),
                        w(" of "),
                        text("n__"),
                        w(&format!(" rows `{}` and `{}` are both there and differ, and the first one is taken", show(one), show(two))),
                        of("a__ <> b__")
                    ));
                }
            }
        }
    }
    Ok(if lines.is_empty() { s } else { s + &in_order(&lines) })
}

/// Queries that give `says`, one after the other, in statements that an engine still reads: ClickHouse takes no more than 256 KB at once,
/// and what DuckDB needs to plan one grows much faster than its length.
pub fn in_order(lines: &[String]) -> String {
    const LONG: usize = 40_000;
    let mut parts: Vec<Vec<String>> = vec![];
    let mut size = LONG;
    for (i, l) in lines.iter().enumerate() {
        size += l.len();
        if size > LONG {
            parts.push(vec![]);
            size = l.len();
        }
        parts.last_mut().unwrap().push(format!("SELECT {i} AS no__, says FROM ({l}) AS l{i}"));
    }
    parts.iter().map(|p| format!("SELECT says FROM ({}) AS l ORDER BY no__;\n", p.join(" UNION ALL\n"))).collect()
}

/// What the texts of SQL behind new tables leave out, multiply, and put in the place of something else: the rows know it. And whether
/// the question is made of nothing that an engine could refuse.
pub fn texts<'a>(g: &Gen<'a>, outs: &[&'a Output]) -> Result<Vec<(String, bool)>> {
    let text = |x: &str| g.d.as_text(x);
    let w = |t: &str| g.d.text(t);
    let mut out = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for o in outs {
        let made_of = crate::contract::Uses::of(g.p, &o.question);
        for e in g.p.entities.iter().filter(|e| made_of.things.contains(&e.name)) {
            let From::Sql { own, .. } = &e.from else { continue };
            if !seen.insert(&e.name) {
                continue;
            }
            let bare = g.bare();
            let sql = bare.own_rows(e, own)?;
            let bounds: Vec<&str> = g.news.values().map(|n| n.bound.as_str()).collect();
            let inside = crate::inside::read(&sql, g.d);
            let mut looks = inside.looks(&bounds, &own.text());
            let all = looks.len();
            looks.truncate(crate::inside::MANY);
            if looks.len() < all {
                out.push((format!("SELECT {} AS says", w(&format!("  {}: only {} of {all} questions about its text are asked: it is long", e.name, looks.len()))), true));
            }
            for l in looks {
                let at = format!("  {}{}: ", e.name, l.at);
                let (n, m, k) = (text("n__"), text("m__"), text("k__"));
                // what it says, and when there is something to say
                let mut say = |words: &[&str], only: &str| {
                    let one = (format!("SELECT concat({}) AS says FROM ({}) AS x__ WHERE {only}", words.join(", "), l.sql), l.safe);
                    if !out.contains(&one) {
                        out.push(one);
                    }
                };
                match &l.words {
                    Words::Filters(all) => {
                        let one = |(i, (c, guard)): (usize, &(String, bool))| {
                            let none = if *guard { "''".to_string() } else { w(&format!(", none by `{c}`")) };
                            let but = format!("CASE WHEN k{i}__ > 0 THEN concat({}, {}, {}) ELSE '' END", w(" ("), text(&format!("k{i}__")), w(" because something is missing)"));
                            format!("CASE WHEN m{i}__ = 0 THEN {none} ELSE concat({}, {}, {}, {but}) END", w(", "), text(&format!("m{i}__")), w(&format!(" by `{c}`")))
                        };
                        let each: Vec<String> = all.iter().enumerate().map(one).collect();
                        let some = all.iter().enumerate().filter(|(_, c)| !c.1).map(|_| "true".to_string()).chain(all.iter().enumerate().filter(|(_, c)| c.1).map(|(i, _)| format!("m{i}__ > 0"))).collect::<Vec<_>>().join(" OR ");
                        let list = format!("substring(concat({}, ''), 3)", each.join(", "));
                        say(&[&w(&format!("{at}of ")), &n, &w(" rows are left out: "), &list], &format!("n__ > 0 AND ({some})"));
                    }
                    Words::Branches(all) => {
                        let none = all.iter().enumerate().map(|(i, (c, _))| format!("CASE WHEN m{i}__ = 0 THEN {} ELSE '' END", w(&format!(", `{c}`")))).collect::<Vec<_>>().join(", ");
                        let some = (0..all.len()).map(|i| format!("m{i}__ = 0")).collect::<Vec<_>>().join(" OR ");
                        say(&[&w(&format!("{at}no row meets ")), &format!("substring(concat({none}, ''), 3)"), &w(" (of "), &n, &w(")")], &format!("n__ > 0 AND ({some})"));
                        for (i, (c, _)) in all.iter().enumerate().filter(|(_, c)| c.1) {
                            say(&[&w(&format!("{at}every row meets `{c}` (")), &n, &w(")")], &format!("n__ >= 10 AND m{i}__ = n__"));
                        }
                    }
                    Words::Limit { all, least } => say(&[&w(&format!("{at}nothing comes near the limit of `{all}`: the {} is ", if *least { "highest" } else { "lowest" })), &text("end__"), &w(". Is it a limit in another unit?")], "m__ = 0"),
                    Words::Having(c) => say(&[&w(&format!("{at}`{c}` leaves out ")), &m, &w(" of "), &n, &w(" groups")], "m__ > 0"),
                    Words::Join { alias, left, sums } => {
                        if !left {
                            say(&[&w(&format!("{at}the join leaves out ")), &m, &w(" of "), &n, &w(&format!(" rows that find no partner in `{alias}`"))], "m__ > 0");
                        }
                        let but = if sums.is_empty() { String::new() } else { format!(": `{}` counts them all", sums.join("`, `")) };
                        say(&[&w(&format!("{at}the join with `{alias}` makes ")), &k, &w(" rows out of "), &text("n__ - m__"), &w(&but)], "k__ > n__ - m__");
                    }
                    Words::Fallback { all, first } => say(&[&w(&format!("{at}in `{all}` both are there and differ in ")), &m, &w(" of "), &n, &w(&format!(" rows, and `{first}` is taken"))], "m__ > 0"),
                    Words::Order(c) => say(&[&w(&format!("{at}`{c}` puts ")), &m, &w(" of "), &n, &w(" rows at the same place as another one that says something else: which of them comes first can change from run to run")], "m__ > 0"),
                }
            }
            // what was there on the way, and is not there at the end
            let read: std::collections::BTreeSet<&str> = own.pieces.iter().filter_map(|p| if let Piece::Source(t) = p { Some(t.name.as_str()) } else { None }).collect();
            let tables: Vec<(String, String, Vec<String>)> = g.p.sources.iter().filter(|s| read.contains(s.name.as_str())).map(|s| {
                // `id` of another table is another thing
                let same = s.key.len() == e.key.len() && s.key.iter().all(|k| e.key.contains(k));
                let from = g.news.get(&s.name).filter(|n| n.bound != "true").map_or(s.name.clone(), |n| format!("(SELECT * FROM {} WHERE {}) AS r__", s.name, n.bound));
                (s.name.clone(), if same { from } else { String::new() }, s.columns.iter().map(|c| c.name.clone()).chain(s.ignores.iter().map(|i| i.0.clone())).collect())
            }).collect();
            if let Some(sql) = inside.gone(&e.key, &tables) {
                let line = [w(&format!("  {}: of ", e.name)), text("n__"), w(&format!(" `{}` in `", e.key.join(", "))), "at__".into(), w("` "), text("m__"), w(" are not there at the end, for example "), "one__".into()];
                out.push((format!("SELECT concat({}) AS says FROM ({sql}) AS x__", line.join(", ")), true));
            }
        }
    }
    Ok(out)
}

/// Names of a table that split its rows into a few sorts: lists, `true` and `false`.
fn sorts(g: &Gen, o: &Output, dims: &[String], numbers: &[String]) -> Vec<String> {
    let root = g.types.borrow().root(&o.question).ok().flatten();
    let named = o.question.by.iter().zip(dims).chain(o.question.items.iter().zip(numbers).filter(|_| o.question.each.is_some()));
    named.filter(|(n, _)| {
        let E::Path(p) = &n.expr.e else { return false };
        let mut p = p.clone();
        if root.is_some_and(|r| p.len() > 1 && p[0] == r.name) {
            p.remove(0);
        }
        let mut home = root;
        for (i, _) in p.iter().enumerate() {
            let Some(e) = home else { return false };
            match way(g.p, e, &p[i..]) {
                Some(Found::Column(c)) => return c.role != Role::Plain || c.ty == "bool" || c.values.is_some(),
                Some(Found::Link(l)) => home = g.p.entity(&l.to),
                _ => return false,
            }
        }
        false
    })
    .map(|(_, c)| c.clone())
    .take(4)
    .collect()
}

/// Texts that nobody can tell apart, and keys that do not look like the others.
pub fn odd(g: &Gen, s: &Source, things: &[&Entity]) -> Vec<Check> {
    let d = g.d;
    let news = g.news.get(&s.name);
    let known = news.and_then(|n| n.known.clone());
    let fresh = news.map_or("true".to_string(), |n| n.fresh.clone());
    let bound = news.map_or("true".to_string(), |n| n.bound.clone());
    let last = s.arrives.as_ref().map(|a| format!(" ORDER BY {} LIMIT 100000", g.d.sorted(&q(a), true))).unwrap_or_default();
    let used = crate::world::used(g.p);
    let mut out = vec![];
    let texts: Vec<&Column> = s.columns.iter().filter(|c| c.ty == "text" && used.contains(&(s.name.clone(), c.name.clone()))).collect();
    if !texts.is_empty() {
        let unseen = r"[\x{0}-\x{8}\x{e}-\x{1f}\x{7f}\x{ad}\x{200b}-\x{200f}\x{2028}\x{2029}\x{2060}\x{feff}]";
        let own = |word: &str| ours(word, s.columns.iter().map(|c| &c.name));
        let one = |c: &&Column| {
            let n = q(&c.name);
            let never = known.as_ref().map(|k| format!(" AND (SELECT count(*) FROM {} WHERE {k} AND {}) = 0", s.name, d.matches(&n, unseen))).unwrap_or_default();
            format!("SELECT {} AS {}, count(*) AS {}, {} AS {} FROM {} WHERE {fresh} AND {}{never} HAVING count(*) > 0", g.d.text(&c.name), q(&own("column")), own("row_count"), d.replaced(&format!("min({})", d.there(&n)), unseen, "?"), own("for_example"), s.name, d.matches(&n, unseen))
        };
        out.push(Check { name: format!("{} has texts with characters that nobody sees: two of them can look the same", s.name), sql: texts.iter().map(one).collect::<Vec<_>>().join(" UNION ALL "), ..Check::default() });
    }
    let mut keys: Vec<&str> = things.iter().flat_map(|e| &e.key).map(String::as_str).collect();
    keys.extend(things.iter().flat_map(|e| &e.links).flat_map(|l| &l.on).filter_map(|x| if let E::Path(p) = &x.e && p.len() == 1 { Some(p[0].as_str()) } else { None }));
    for c in s.columns.iter().filter(|c| c.ty == "text" && c.values.is_none() && keys.contains(&c.name.as_str())) {
        let n = q(&c.name);
        let full = d.replaced(&d.replaced(&n, r"\p{L}", "a"), "[0-9]", "9");
        let short = d.replaced(&d.replaced(&n, r"\p{L}+", "a"), "[0-9]+", "9");
        let old = known.as_ref().map_or("0".to_string(), |k| format!("max(CASE WHEN {k} THEN 1 ELSE 0 END)"));
        let shapes = |shape: &str| format!("SELECT {shape} AS shape__, count(DISTINCT {n}) AS n__, min({n}) AS one__, {old} AS old__ FROM (SELECT * FROM {} WHERE {bound}{last}) AS l WHERE {n} IS NOT NULL AND {n} <> '' GROUP BY shape__", s.name);
        let odd = |shape: &str| format!("SELECT shape__, n__, one__, old__, sum(n__) OVER () AS all__, max(n__) OVER () AS most__, first_value(one__) OVER (ORDER BY n__ DESC, one__ ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS usual__ FROM ({}) AS g", shapes(shape));
        // 14 digits, or at least digits: the closest of the two that holds for almost all of them
        out.push(Check {
            name: format!("{}.{}: a few do not look like the others: are they real ones?", s.name, c.name),
            sql: format!(
                "SELECT one__ AS one, usual__ AS others_look_like, n__ AS so_many, all__ AS of_all FROM ({} UNION ALL SELECT * FROM ({}) AS t WHERE most__ * 100 < 98 * all__) AS o WHERE n__ < most__ AND all__ >= {SOME} AND most__ * 100 >= 98 * all__ AND old__ = 0 ORDER BY so_many DESC, one LIMIT 3",
                odd(&full),
                odd(&short)
            ),
            ..Check::default()
        });
    }
    out
}
