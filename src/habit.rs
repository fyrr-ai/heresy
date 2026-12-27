//! What a source has always been like. Its last rows tell it, nobody writes it down; new rows that are not like that are looked at before anything is written.

use std::collections::BTreeSet;

use crate::ast::*;
use crate::check::Ty;
use crate::guard::Check;
use crate::sql::{Gen, ours, q};

/// So many of the last rows say what is usual, in pieces as large as what is new.
const LAST: u64 = 100_000;
/// More new rows than this are judged by a part of them.
const PIECE: u64 = 5_000;
/// Smaller loads say little.
const FEW: u64 = 10;
/// So many rows without a value are looked at where every row always had one.
const HANDFUL: u64 = 5;

/// Where so many rows of a load were without a value before, it is usual to have none.
const OFTEN: f64 = 0.2;

struct Look<'a, 'b> {
    g: &'b Gen<'a>,
    s: &'b Source,
    /// when a row arrived
    a: String,
    after: String,
    known: String,
    /// how many rows are new
    new: u64,
}

fn number(c: &Column) -> bool {
    matches!(c.ty.as_str(), "int" | "decimal" | "float")
}

fn moment(c: &Column) -> bool {
    matches!(c.ty.as_str(), "time" | "date")
}

fn simple(c: &Column) -> bool {
    number(c) || moment(c) || matches!(c.ty.as_str(), "text" | "bool")
}

/// The columns that a fingerprint of a row is made of.
pub fn plain(s: &Source) -> Vec<String> {
    s.columns.iter().filter(|c| simple(c)).map(|c| q(&c.name)).collect()
}

/// The checks of what is new in a source. `batch`: which of the loads that were stopped before a row belongs to.
pub fn habits<'a>(g: &Gen<'a>, s: &'a Source, things: &[&'a Entity], n: usize, batch: &str) -> Vec<Check> {
    let Some(news) = g.news.get(&s.name) else { return vec![] };
    let (Some(after), Some(known)) = (news.after.clone(), news.known.clone()) else { return vec![] };
    let arrives = s.arrives.clone().expect("it has news");
    let l = Look { g, s, a: q(&arrives), after, known, new: news.count };
    if l.new == 0 {
        return vec![];
    }
    let versions: BTreeSet<&String> = things.iter().filter_map(|e| if let From::Source { latest, .. } = &e.from { latest.as_ref() } else { None }).collect();
    let mut keys: BTreeSet<&String> = things.iter().flat_map(|e| &e.key).collect();
    let key: Vec<&String> = things.iter().map(|e| &e.key).max_by_key(|k| k.len()).unwrap_or(&s.key).iter().filter(|k| s.columns.iter().any(|c| c.name == **k)).collect();
    keys.extend(&s.key);
    let own = |c: &&Column| c.name != arrives && !versions.contains(&c.name);
    let (rows, loads) = (format!("rows_{n}__"), format!("loads_{n}__"));
    let cols: Vec<&Column> = s.columns.iter().filter(|c| simple(c) && c.name != arrives).collect();
    if cols.is_empty() {
        return vec![];
    }
    // `customer_id` of an order may be the same in all rows, its own number may not: a key says nothing here
    let judged: Vec<&Column> = cols.iter().copied().filter(own).filter(|c| !keys.contains(&c.name)).collect();
    let mut out = if l.new < HANDFUL { vec![] } else { l.columns(&judged, &deciding(g.p, s, things), &rows, &loads) };
    out.extend(cols.iter().copied().filter(own).filter(|c| moment(c)).filter_map(|c| l.future(c, &rows)));
    out.extend(judged.iter().filter_map(|c| l.step(c, things, &rows)));
    out.extend(cols.iter().filter(|c| c.ty == "text" && keys.contains(&c.name)).map(|c| l.blanks(c, &rows)));
    if let Some(c) = out.first_mut() {
        c.before = l.tables(&cols, &judged, batch, &rows, &loads);
    }
    let rest: Vec<&Column> = judged.iter().copied().collect();
    if !key.is_empty() && rest.len() >= 3 && rest.iter().any(|c| c.ty == "time" || c.ty == "date" && rest.len() >= 4) {
        out.push(l.twins(&key, &rest, &s.columns.iter().filter(|c| !simple(c)).collect::<Vec<_>>()));
    }
    // how many are usual, only a run knows that has counted them
    if !news.upto.is_empty() {
        out.extend(l.usual(&g.arrival(s, &news.upto), &g.arrival(s, &news.mark), l.new, n));
    }
    out
}

/// Columns that decide which rows meet, in what an amount is counted and what counts at all: with a wrong one of these every number is wrong.
fn deciding(p: &Program, s: &Source, things: &[&Entity]) -> BTreeSet<String> {
    let (mut seen, mut out) = (BTreeSet::new(), BTreeSet::new());
    for e in things {
        for l in &e.links {
            let keys: Vec<X> = p.entity(&l.to).filter(|_| l.on.is_empty()).iter().flat_map(|t| &t.key).map(|k| crate::sql::at(l.span, &[k])).collect();
            l.on.iter().chain(&keys).for_each(|x| crate::world::touched(p, e, x, &mut seen, &mut out));
        }
    }
    let units = s.columns.iter().filter_map(|c| c.unit.as_ref()).flat_map(|u| u.over.iter().chain(&u.under)).cloned();
    let states = s.columns.iter().filter(|c| c.role == Role::State).map(|c| c.name.clone());
    out.into_iter().filter(|(t, _)| *t == s.name).map(|(_, c)| c).chain(units).chain(states).collect()
}

/// So many of its things say whether one of them is usually known by something else than its number.
const SOME: u64 = 50;

/// By what a thing is known besides its own number: what leads to its partners, and what is called an id.
fn outside<'a>(p: &Program, s: &'a Source, e: &Entity) -> Vec<Vec<&'a Column>> {
    let units: BTreeSet<&String> = s.columns.iter().filter_map(|c| c.unit.as_ref()).flat_map(|u| u.over.iter().chain(&u.under)).collect();
    let fits = |c: &&Column| matches!(c.ty.as_str(), "int" | "text") && c.values.is_none() && c.unit.is_none() && !units.contains(&c.name) && !e.key.contains(&c.name) && Some(&c.name) != s.arrives.as_ref();
    let mut led: BTreeSet<&str> = BTreeSet::new();
    for l in &e.links {
        let own = p.entity(&l.to).filter(|_| l.on.is_empty()).map(|t| t.key.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_default();
        led.extend(l.on.iter().filter_map(|x| if let E::Path(p) = &x.e && p.len() == 1 { Some(p[0].as_str()) } else { None }).chain(own));
    }
    let called = |c: &&Column| { let n = c.name.to_lowercase(); ["_id", "_key", "_ref", "_no", "_number", "_uuid", "reference"].iter().any(|w| n.ends_with(w)) };
    let some = |keep: &dyn Fn(&&Column) -> bool| s.columns.iter().filter(fits).filter(keep).collect::<Vec<_>>();
    let mut out = vec![some(&|c| led.contains(c.name.as_str())), some(&|c| led.contains(c.name.as_str()) || called(c))];
    out.retain(|v| v.len() >= 2);
    out.dedup_by_key(|v| v.len());
    out
}

/// Is one of them the other one, sent again under a new number? And is one key written in two ways?
/// Told when a source is seen for the first time, and when it happens for the first time.
pub fn alike(g: &Gen, s: &Source, e: &Entity) -> Vec<Check> {
    let news = g.news.get(&s.name);
    let known = news.and_then(|n| n.known.clone());
    let bound = news.map_or("true".to_string(), |n| n.bound.clone());
    let last = s.arrives.as_ref().map(|a| format!(" ORDER BY {} LIMIT {LAST}", g.d.sorted(&q(a), true))).unwrap_or_default();
    let then = known.clone().unwrap_or("true".into());
    let own = |word: &str| ours(word, s.columns.iter().map(|c| &c.name));
    let mut out = vec![];
    if let [key] = &e.key[..] {
        for ids in outside(g.p, s, e) {
            let names = ids.iter().map(|c| q(&c.name)).collect::<Vec<_>>().join(", ");
            let there = ids.iter().map(|c| if c.ty == "text" { format!("{0} IS NOT NULL AND {0} <> ''", q(&c.name)) } else { format!("{} IS NOT NULL", q(&c.name)) }).collect::<Vec<_>>().join(" AND ");
            let k = q(key);
            let of = |all: &str| format!("SELECT {names}, count(DISTINCT {k}) AS alike__, count(DISTINCT CASE WHEN {then} THEN {k} END) AS then__ FROM (SELECT * FROM {} WHERE {bound}{last}) AS l WHERE {there} GROUP BY {names}{all}", s.name);
            let (few, words) = match &known {
                // it has always been one, and now it is two
                Some(_) => ("some__ = all__ AND alike__ > then__", format!("so far there was one {} for each `{}`, and now there are more: is it the same one under a new `{key}`?", e.name, names.replace('"', ""))),
                None => ("some__ < all__ AND some__ >= 0.98 * all__", format!("almost every {} has a `{}` of its own, and some share one: are they the same one under two `{key}`?", e.name, names.replace('"', ""))),
            };
            out.push(Check {
                name: format!("{}: {words}", s.name),
                sql: format!(
                    "SELECT {names}, alike__ AS {}, all__ AS {} FROM ({}) AS g CROSS JOIN (SELECT sum(then__) AS all__, sum(CASE WHEN then__ > 0 THEN 1 ELSE 0 END) AS some__ FROM ({}) AS h) AS n WHERE alike__ > 1 AND all__ >= {SOME} AND {few} ORDER BY alike__ DESC, {names} LIMIT 3",
                    own("alike"),
                    own("of_all"),
                    of(""),
                    of("")
                ),
                ..Check::default()
            });
        }
    }
    let plain = |x: &str| g.function("lower", &[format!("trim({x})")], &|_| Ty::Text);
    for c in s.columns.iter().filter(|c| c.ty == "text" && c.values.is_none() && e.key.contains(&c.name)) {
        let k = q(&c.name);
        let new = if known.is_some() { format!(" AND count(DISTINCT CASE WHEN {then} THEN {k} END) < count(DISTINCT {k})") } else { String::new() };
        out.push(Check {
            name: format!("{}.{} is written in two ways, and each of them is a {} of its own", s.name, c.name, e.name),
            sql: format!("SELECT min({k}) AS {one}, max({k}) AS {} FROM (SELECT * FROM {} WHERE {bound}{last}) AS l WHERE {k} IS NOT NULL GROUP BY {} HAVING count(DISTINCT {k}) > 1{new} ORDER BY {one} LIMIT 3", own("another"), s.name, plain(&k), one = own("one")),
            ..Check::default()
        });
    }
    out
}

/// A source in which nothing is new: is that usual?
pub fn silence(g: &Gen, s: &Source, n: usize, now: &str) -> Vec<Check> {
    let (Some(news), Some(arrives)) = (g.news.get(&s.name), &s.arrives) else { return vec![] };
    if news.mark.is_empty() || !s.columns.iter().any(|c| c.name == *arrives && c.ty == "time") {
        return vec![];
    }
    let bound = format!("{} <= {}", q(arrives), g.arrival(s, &news.mark));
    let l = Look { g, s, a: q(arrives), after: "false".into(), known: bound, new: 0 };
    let last = g.arrival(s, &news.mark);
    let mut out = l.usual(now, &last, 0, n);
    let (gap, lag) = (|a: &str, b: &str| g.d.seconds(a, b), g.d.neighbour(false, "a__", "ORDER BY a__"));
    out.push(Check {
        name: format!("{}: nothing has arrived for longer than ever", s.name),
        sql: format!(
            "SELECT round({now_} / 3600.0, 1) AS hours, round(max(gap__) / 3600.0, 1) AS longest_so_far FROM (SELECT {g1} AS gap__ FROM (SELECT a__, {lag} AS b__ FROM (SELECT DISTINCT {a} AS a__ FROM {src} WHERE {known} ORDER BY a__ DESC LIMIT {LAST}) AS d) AS p WHERE b__ IS NOT NULL) AS g HAVING count(*) >= 10 AND {now_} > 86400 AND {now_} > 2 * max(gap__)",
            now_ = gap(&last, now),
            g1 = gap("b__", "a__"),
            a = l.a,
            src = s.name,
            known = l.known
        ),
        ..Check::default()
    });
    out
}

impl Look<'_, '_> {
    /// A word of ours beside the columns of the source.
    fn own(&self, word: &str) -> String {
        ours(word, self.s.columns.iter().map(|c| &c.name))
    }

    fn stop(&self, name: String, sql: String) -> Check {
        Check { name, sql, stops: true, ..Check::default() }
    }

    /// Of many new rows a part is looked at, and as large a part of the old ones.
    fn part(&self, of: &[String]) -> String {
        let k = self.new / PIECE;
        if k > 1 && !of.is_empty() { format!(" AND {} % {k} = 0", self.g.d.hash(of)) } else { String::new() }
    }

    /// Nothing, or what an engine or a program writes when it has nothing.
    fn blank(&self, c: &Column) -> String {
        let n = q(&c.name);
        match c.ty.as_str() {
            "text" => format!("coalesce({n}, '') = ''"),
            "int" | "decimal" | "float" => format!("coalesce({n}, 0) = 0"),
            "date" | "time" => format!("({n} IS NULL OR {n} <= {})", self.g.d.day("1970-01-01")),
            _ => format!("{n} IS NULL"),
        }
    }

    /// The last rows and the new ones, in loads: those that arrived together, or pieces as large as what is new.
    fn tables(&self, cols: &[&Column], judged: &[&Column], batch: &str, rows: &str, loads: &str) -> String {
        let (d, a, src) = (self.g.d, &self.a, &self.s.name);
        let names = cols.iter().map(|c| q(&c.name)).collect::<Vec<_>>().join(", ");
        let by: Vec<String> = cols.iter().map(|c| q(&c.name)).collect();
        let part = self.part(&by);
        let piece = (self.new / (self.new / PIECE).max(1)).max(FEW);
        let stats: String = judged.iter().enumerate().map(|(i, c)| {
            let n = q(&c.name);
            let at = |word: &str| self.own(&format!("{word}_{i}"));
            let ends = if moment(c) { String::new() } else { format!(", min({n}) AS {}, max({n}) AS {}, count(DISTINCT {n}) AS {}", at("lo"), at("hi"), at("u")) };
            format!(", sum(CASE WHEN {} THEN 1 ELSE 0 END) AS {}{ends}", self.blank(c), at("e"))
        }).collect();
        format!(
            "{}\nSELECT *, CASE WHEN days__ * {FEW} <= old__ THEN {} WHEN new__ = 1 THEN {} ELSE {} END AS w__ FROM (SELECT *, max(CASE WHEN new__ = 0 THEN d__ ELSE 0 END) OVER () AS days__, sum(CASE WHEN new__ = 0 THEN 1 ELSE 0 END) OVER () AS old__ FROM (\
             SELECT *, dense_rank() OVER (PARTITION BY new__ ORDER BY a__ DESC) AS d__, row_number() OVER (PARTITION BY new__ ORDER BY a__ DESC) AS r__ FROM (\
             SELECT * FROM (SELECT {names}, {a} AS a__, 0 AS new__, 0 AS b__ FROM {src} WHERE {}{part} ORDER BY {a} DESC LIMIT {LAST}) AS k UNION ALL SELECT {names}, {a} AS a__, 1 AS new__, {batch} AS b__ FROM {src} WHERE {}{part}) AS u) AS v) AS w;\n\
             {}\nSELECT new__, w__, count(*) AS n__{stats} FROM {rows} GROUP BY new__, w__;\n",
            d.temp(rows),
            d.wide("d__"),
            d.wide("b__"),
            d.wide(&d.div("r__ - 1", piece)),
            self.known,
            self.after,
            d.temp(loads)
        )
    }

    /// A column that is empty, or the same everywhere, and never was. After a sale nobody has a discount, and in a campaign everybody
    /// has the same coupon: where many rows have always been without a value, and where a text decides nothing, that is only told.
    fn columns(&self, judged: &[&Column], deciding: &BTreeSet<String>, rows: &str, loads: &str) -> Vec<Check> {
        let mut out = vec![];
        for (i, c) in judged.iter().enumerate() {
            let decides = deciding.contains(&c.name);
            let name = format!("{}.{}", self.s.name, c.name);
            let at = |word: &str| self.own(&format!("{word}_{i}"));
            let e = at("e");
            let what = if number(c) { "is empty or 0" } else { "is empty" };
            // three rows of eleven say nothing about a load of two hundred: loads of its own size are asked, if there are some
            let most = format!("(CASE WHEN sum(CASE WHEN o.n__ * 4 >= f.n__ THEN 1 ELSE 0 END) >= 5 THEN max(CASE WHEN o.n__ * 4 >= f.n__ THEN o.{e} * 1.0 / o.n__ ELSE 0 END) ELSE max(o.{e} * 1.0 / o.n__) END)");
            let empty = |stops: bool, usual: &str| Check {
                unit_of: Some(self.s.name.clone()),
                stops,
                ..self.stop(
                    format!("{name} {what} in more of the new rows than it ever was"),
                    format!(
                        "SELECT f.n__ AS new_rows, f.{e} AS without_a_value, round(100.0 * {most}) AS percent_at_most_so_far FROM (SELECT w__, n__, {e} FROM {loads} WHERE new__ = 1 AND n__ >= {HANDFUL}) AS f \
                         CROSS JOIN (SELECT n__, {e} FROM {loads} WHERE new__ = 0 AND n__ >= {FEW}) AS o GROUP BY f.w__, f.n__, f.{e} \
                         HAVING count(*) >= 5 AND ((f.n__ >= {FEW} AND f.{e} >= {HANDFUL} AND f.{e} >= ({most} + 0.3) * f.n__) OR (f.{e} = f.n__ AND {most} < 1 AND f.n__ * ln((sum(o.{e}) + 1.0) / (sum(o.n__) + 2.0)) < -13.8)){usual} LIMIT 3"
                    ),
                )
            };
            if decides {
                out.push(empty(true, ""));
            } else {
                out.push(empty(true, &format!(" AND {most} < {OFTEN}")));
                out.push(empty(false, &format!(" AND {most} >= {OFTEN}")));
            }
            if moment(c) {
                continue;
            }
            // the number of an invoice is the same in all rows of a small load, and it is always a new one: such a column says something only where a load usually holds many values
            let (lo, hi, n, u) = (at("lo"), at("hi"), q(&c.name), at("u"));
            let alike = |stops: bool, usual: &str| Check {
                unit_of: Some(self.s.name.clone()),
                stops,
                ..self.stop(
                    format!("{name} is the same in all new rows, and never was"),
                    format!(
                        "SELECT f.n__ AS new_rows, f.{lo} AS all_are, coalesce(o.n__, 0) AS so_many_so_far, t.m__ AS of_rows FROM (SELECT * FROM {loads} WHERE new__ = 1 AND n__ >= {FEW} AND {lo} = {hi} AND {e} = 0) AS f \
                         CROSS JOIN (SELECT count(*) AS loads__, sum(CASE WHEN {lo} = {hi} AND {e} = 0 THEN 1 ELSE 0 END) AS same__, sum({u}) AS seen__, min({u}) AS least__, max({e} * 1.0 / n__) AS most__ FROM {loads} WHERE new__ = 0 AND n__ >= {FEW}) AS h \
                         CROSS JOIN (SELECT count(*) AS m__, count(DISTINCT {n}) AS values__ FROM {rows} WHERE new__ = 0) AS t LEFT JOIN (SELECT {n} AS v__, count(*) AS n__ FROM {rows} WHERE new__ = 0 GROUP BY {n}) AS o ON o.v__ = f.{lo} \
                         WHERE h.loads__ >= 10 AND h.same__ = 0 AND f.n__ * ln((coalesce(o.n__, 0) + 1.0) / (t.m__ + 2.0)) < -13.8 AND (coalesce(o.n__, 0) > 0 OR h.seen__ >= 2 * t.values__ OR h.least__ >= 10){usual} LIMIT 3"
                    ),
                )
            };
            if decides {
                out.push(alike(true, ""));
            } else if number(c) {
                out.push(alike(true, &format!(" AND h.most__ < {OFTEN}")));
                out.push(alike(false, &format!(" AND h.most__ >= {OFTEN}")));
            } else {
                out.push(alike(false, ""));
            }
        }
        out
    }

    /// Something that happened after we were told of it: a clock or a time zone is wrong.
    fn future(&self, c: &Column, rows: &str) -> Option<Check> {
        let arrives = self.s.columns.iter().find(|k| Some(&k.name) == self.s.arrives.as_ref())?;
        let day = |v: &str| self.g.d.day_of(v, None);
        let n = q(&c.name);
        let late = match (arrives.ty.as_str(), c.ty.as_str()) {
            ("time", "time") => format!("{n} > a__"),
            ("time", _) => format!("{n} > {}", day("a__")),
            ("date", _) => format!("{} > a__", day(&n)),
            _ => return None,
        };
        let (new, later) = (self.own("new_rows"), self.own("later"));
        Some(self.stop(
            format!("{}.{} is later than the row arrived, and never was", self.s.name, c.name),
            format!(
                "SELECT {new}, {later} FROM (SELECT sum(new__) AS {new}, sum(CASE WHEN {late} THEN new__ ELSE 0 END) AS {later}, sum(CASE WHEN new__ = 0 THEN 1 ELSE 0 END) AS old__, sum(CASE WHEN {late} THEN 1 - new__ ELSE 0 END) AS was__ FROM {rows}) AS t WHERE {later} >= 3 AND {later} * 100 >= {new} AND old__ >= 100 AND was__ = 0"
            ),
        ))
    }

    /// A rate of a currency moves by a few hundredths from day to day, not by a tenth.
    fn step(&self, c: &Column, things: &[&Entity], rows: &str) -> Option<Check> {
        let u = c.unit.as_ref().filter(|_| number(c) && c.ty != "int")?;
        let is_column = |n: &&String| self.s.columns.iter().any(|k| k.name == **n);
        let of: Vec<String> = u.under.iter().chain(&u.over).filter(is_column).map(|n| q(n)).collect();
        u.under.iter().find(is_column)?;
        let day = things.iter().flat_map(|e| &e.key).find(|k| self.s.columns.iter().any(|c| c.name == **k && moment(c))).map_or("a__".to_string(), |k| q(k));
        let n = format!("CAST({} AS {})", q(&c.name), self.g.d.type_name(Ty::Float));
        let before = self.g.d.neighbour(false, &n, &format!("PARTITION BY {} ORDER BY {day}, a__", of.join(", ")));
        let show = of.join(", ");
        let (on, was, is) = (self.own("on_"), self.own("was"), self.own("is_now"));
        Some(self.stop(
            format!("{}.{} makes a larger step than ever: is it the right way round, and the right rate?", self.s.name, c.name),
            format!(
                "SELECT {show}, {on}, {was}, {is} FROM (SELECT *, max(CASE WHEN new__ = 0 THEN abs(ln({is} / {was})) ELSE 0 END) OVER () AS most__ FROM (SELECT {show}, new__, {day} AS {on}, {n} AS {is}, {before} AS {was} FROM {rows}) AS t WHERE {was} > 0 AND {is} > 0) AS s \
                 WHERE new__ = 1 AND abs(ln({is} / {was})) > 0.095 AND abs(ln({is} / {was})) > 2 * most__ LIMIT 5"
            ),
        ))
    }

    /// `Alice` and `Alice ` look the same and are two.
    fn blanks(&self, c: &Column, rows: &str) -> Check {
        let n = q(&c.name);
        self.stop(
            format!("{}.{} has blanks at its ends, and it is a key: two keys would look the same", self.s.name, c.name),
            format!("SELECT DISTINCT concat('[', {n}, ']') AS {} FROM {rows} WHERE new__ = 1 AND {n} <> trim({n}) AND (SELECT count(*) FROM {rows} WHERE new__ = 0 AND {n} <> trim({n})) = 0 LIMIT 3", self.own("value")),
        )
    }

    /// The same things once more under other names.
    fn twins(&self, key: &[&String], rest: &[&Column], other: &[&Column]) -> Check {
        let (d, a, src) = (self.g.d, &self.a, &self.s.name);
        let text = |c: &&Column| d.as_text(&q(&c.name));
        let (k, r): (Vec<String>, Vec<String>) = (key.iter().map(|k| q(k)).collect(), rest.iter().map(|c| q(&c.name)).chain(other.iter().map(text)).collect());
        let part = self.part(&r);
        let cols = format!("{} AS h__, {} AS k__", d.hash(&r), d.hash(&k));
        self.stop(
            format!("{src}: new rows are the same as others in everything but their {}: did they come twice?", key.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")),
            format!(
                "SELECT new_rows, like_others FROM (SELECT sum(now__) AS new_rows, sum(CASE WHEN things__ > 1 THEN now__ ELSE 0 END) AS like_others, sum(then__) AS old_rows, sum(CASE WHEN were__ > 1 THEN then__ ELSE 0 END) AS old_twins FROM (\
                 SELECT h__, count(DISTINCT k__) AS things__, count(DISTINCT CASE WHEN new__ = 0 THEN k__ END) AS were__, sum(new__) AS now__, sum(CASE WHEN new__ = 0 THEN 1 ELSE 0 END) AS then__ FROM (\
                 SELECT * FROM (SELECT {cols}, 0 AS new__ FROM {src} WHERE {}{part} ORDER BY {a} DESC LIMIT {LAST}) AS k UNION ALL SELECT {cols}, 1 AS new__ FROM {src} WHERE {}{part}) AS u GROUP BY h__) AS t) AS z \
                 WHERE new_rows >= {FEW} AND like_others * 2 >= new_rows AND old_rows >= 50 AND old_twins * 20 <= old_rows",
                self.known, self.after
            ),
        )
    }

    /// How many rows arrived in the same hours a week ago and two weeks ago? A source that often has less than that says nothing; while there are no such weeks, the last days are asked.
    fn usual(&self, to: &str, from: &str, count: u64, n: usize) -> Vec<Check> {
        if !self.s.columns.iter().any(|c| Some(&c.name) == self.s.arrives.as_ref() && c.ty == "time") {
            return vec![];
        }
        let (d, a, src, hours) = (self.g.d, &self.a, &self.s.name, format!("hours_{n}__"));
        let x = d.seconds(a, to);
        let span = format!("least(86400, {})", d.seconds(from, to));
        let few = if count == 0 { "(min(n__) >= 3 OR min(n__) = max(n__))".to_string() } else { format!("min(n__) >= {FEW} AND {count} * 10 < 6 * min(n__)") };
        let short = if count == 0 { "true".to_string() } else { format!("{} <= 86400", d.seconds(from, to)) };
        // a day and its own two weeks before, for each of the last four weeks
        let weeks = format!("FROM {hours} AS p JOIN {hours} AS r ON r.k__ = p.k__ + 7");
        let judged = format!("(SELECT count(*) {weeks} WHERE p.k__ BETWEEN 8 AND 35)");
        let mut out = vec![Check {
            name: if count == 0 { format!("{src}: nothing has arrived, and something always did in these hours") } else { format!("{src}: fewer new rows than are usual in these hours") },
            before: format!(
                "{}\nSELECT {k} AS k__, count(*) AS n__ FROM (SELECT {x} AS x__ FROM {src} WHERE {} AND {a} > {}) AS t WHERE x__ - 86400 * {k} < {span} GROUP BY k__;\n",
                d.temp(&hours),
                self.known,
                d.days_before(to, 43),
                k = d.div("x__", 86400)
            ),
            sql: format!(
                "SELECT {count} AS new_rows, least(p.n__, r.n__) AS usual {weeks} WHERE p.k__ = 7 AND {count} * 10 < 6 * least(p.n__, r.n__) AND {short} AND {judged} >= 14 \
                 AND (SELECT count(*) {weeks} LEFT JOIN {hours} AS o ON o.k__ = p.k__ - 7 WHERE p.k__ BETWEEN 8 AND 35 AND coalesce(o.n__, 0) * 10 < 7 * least(p.n__, r.n__)) = 0 \
                 UNION ALL SELECT {count} AS new_rows, min(n__) AS usual FROM {hours} WHERE k__ BETWEEN 1 AND 28 AND {judged} < 14 HAVING count(*) >= 14 AND count(*) = max(k__) AND {few} AND {short}"
            ),
            ..Check::default()
        }];
        if count >= HANDFUL * FEW {
            out.push(Check {
                name: format!("{src}: more than three times the rows that ever came in these hours"),
                sql: format!("SELECT {count} AS new_rows, max(n__) AS most_so_far FROM {hours} WHERE k__ BETWEEN 1 AND 28 HAVING count(*) >= 14 AND {count} > 3 * max(n__) AND {short}"),
                ..Check::default()
            });
        }
        out
    }
}
