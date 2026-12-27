//! Meaning to SQL: rows of an entity, and questions over them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::ast::*;
use crate::check::{Checker, Found, Ty, find, kept, known, map_paths, without, way};
use crate::db::{Db, Fun};
use crate::fault::{Fault, Result};
use crate::lex::Span;
use crate::show::canon;

/// A stored relation: one row per row of an entity, with every value of rounds up to `level`.
#[derive(Clone, Debug)]
pub struct Node {
    pub entity: String,
    pub level: usize,
    pub table: String,
    pub cols: Vec<Col>,
    pub stored: Option<crate::db::Kept>,
}

#[derive(Clone, Debug)]
pub struct Col {
    pub name: String,
    pub x: X,
    pub level: usize,
}

/// The arrivals of one source, found out once, before a run reads anything else. All of them are conditions in SQL.
#[derive(Clone, Debug, Default)]
pub struct News {
    /// rows that this run may see; a later one waits for the next run
    pub bound: String,
    /// rows that no run has processed
    pub fresh: String,
    /// rows after the last run, also when everything is asked again
    pub after: Option<String>,
    /// rows that were there at the last run
    pub known: Option<String>,
    /// nothing is fresh
    pub quiet: bool,
    /// the rows of the last run are not all there, or there are more of them
    pub behind: bool,
    /// how many rows came after the last run, and between which two arrivals
    pub count: u64,
    pub mark: String,
    pub upto: String,
}

/// Only rows whose `cols` are in the table `keys`.
#[derive(Clone, Debug)]
pub struct Only {
    pub cols: Vec<X>,
    pub keys: String,
}

pub struct Gen<'a> {
    pub p: &'a Program,
    pub d: Db,
    pub nodes: Vec<Node>,
    /// tables that a run has changed already, and how its questions read them from there on
    pub touched: Rc<RefCell<BTreeMap<String, String>>>,
    /// many small databases in one: every table has a column `w`
    pub world: bool,
    /// what a run knows about the arrivals of each source; empty when a question is only asked
    pub news: BTreeMap<String, News>,
    /// of a thing written in SQL, and one that its text reads: only the rows with these values, which are in this table
    pub limits: BTreeMap<(String, String), (Vec<X>, String)>,
    pub types: RefCell<Checker<'a>>,
    /// what texts of SQL mean, by their place in the program
    pub said: RefCell<BTreeMap<*const Own, String>>,
}

/// What a SELECT over one entity needs from elsewhere, collected while its values are written.
struct Scope<'a> {
    e: &'a Entity,
    /// what stands before a column of the base: `t.`, or nothing where there is no table
    of: &'static str,
    /// values the base already has, by meaning
    have: BTreeMap<String, String>,
    base: bool,
    cols: BTreeSet<String>,
    links: BTreeMap<String, BTreeMap<String, X>>,
    /// name of the column, what it sums up, and whether it counts what is still missing instead
    kids: BTreeMap<String, Vec<(String, Call, bool)>>,
    /// does this row count? Asked where values over siblings are written
    counts: Option<String>,
    /// constants that a join wants as columns
    same: Vec<String>,
}

pub fn at(span: Span, names: &[&str]) -> X {
    X::path(names, span)
}

/// A name in SQL. What one database reserves stands in quotes in all of them.
pub fn q(name: &str) -> String {
    if crate::native::is_plain(name) && !crate::db::reserved(name) { name.into() } else { format!("\"{name}\"") }
}

/// A word of ours beside names of the program. One database takes it for the column that is called the same, another one the column for it: then ours
/// gets the two underscores that no name of a program has at its end.
pub fn ours<'n>(word: &str, mut names: impl Iterator<Item = &'n String>) -> String {
    if names.any(|n| n.eq_ignore_ascii_case(word)) { format!("{word}__") } else { word.to_string() }
}

/// Columns that are read under new names, `(read, given)`. ClickHouse takes a name that is given in a SELECT for one that is read there: `a AS b, b AS a`
/// is one of them twice. Is there such a pair? Then each has to say of which table it is.
pub fn hides(cols: &[(String, String)]) -> bool {
    cols.iter().any(|(c, n)| c != n && cols.iter().any(|o| o.0 == *n))
}

/// Values over several joined `tables`. ClickHouse does not find a column of the third table in a value that is called like one of the first two. Is there
/// a value `… AS name` called like a table? Then it gets a word of ours in `cols`, and its name in the SELECT around, whose list this is.
pub fn apart(cols: &mut [String], names: &[&String], tables: &[String]) -> Option<String> {
    let like_table = |n: &String| tables.len() > 2 && tables.contains(n);
    if !names.iter().any(|n| like_table(n)) {
        return None;
    }
    let list = cols.iter_mut().zip(names).enumerate().map(|(i, (c, n))| {
        if !like_table(n) {
            return q(n);
        }
        let value = c.strip_suffix(&q(n)).expect("each with its name").to_string();
        *c = format!("{value}as{i}__");
        format!("as{i}__ AS {}", q(n))
    });
    Some(list.collect::<Vec<_>>().join(", "))
}

/// Between `a` and `b` nothing can come loose: `t.x`, `f(...)`, `(...)`.
fn tight(v: &str) -> String {
    let b = v.as_bytes();
    let word = b.iter().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'"')).count();
    let closed = || {
        let (mut i, mut depth) = (word, 0);
        while i < b.len() {
            if let Some(j) = crate::native::skip(b, i, true) {
                i = j;
                continue;
            }
            depth += i32::from(b[i] == b'(') - i32::from(b[i] == b')');
            i += 1;
            if depth == 0 {
                return i == b.len();
            }
        }
        false
    };
    if word == b.len() || b.get(word) == Some(&b'(') && closed() { v.to_string() } else { format!("({v})") }
}

/// A column name for a value: `customer.country` -> `customer__country`.
pub fn column_name(x: &X, n: usize) -> String {
    match &x.e {
        E::Path(p) => p.join("__"),
        _ => format!("v{n}"),
    }
}

/// The same beside others: a column may be called `customer__country` too, or `v1`.
fn new_name(x: &X, named: &[(String, X)]) -> String {
    let free = |n: &String| !named.iter().any(|(m, _)| m.eq_ignore_ascii_case(n));
    std::iter::once(column_name(x, named.len())).chain((named.len() + 100..).map(|i| format!("v{i}"))).find(free).expect("one of them is free")
}

impl<'a> Gen<'a> {
    pub fn new(p: &'a Program, d: Db) -> Gen<'a> {
        Gen { p, d, nodes: vec![], touched: Rc::default(), world: false, news: BTreeMap::new(), limits: BTreeMap::new(), types: RefCell::new(Checker::of_parts(p)), said: RefCell::new(BTreeMap::new()) }
    }

    /// The same sources, nothing stored.
    pub fn bare(&self) -> Gen<'a> {
        Gen { news: self.news.clone(), ..Gen::new(self.p, self.d) }
    }

    /// The rows of a stored table, for a question in the middle of a run.
    pub fn rows_of(&self, table: &str) -> String {
        self.touched.borrow().get(table).cloned().unwrap_or_else(|| self.d.stored(table))
    }

    /// Two blanks before every line that is not inside of quotes.
    pub fn indent(&self, s: &str) -> String {
        if !s.contains(['\'', '$']) {
            return s.lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n");
        }
        let b = s.trim_end_matches('\n').as_bytes();
        let (mut out, mut i, mut from) = (String::from("  "), 0, 0);
        while i < b.len() {
            // a comment ends with its line
            if matches!(b[i], b'\'' | b'$')
                && let Some(j) = crate::native::skip(b, i, self.d.about().backslash)
            {
                i = j;
                continue;
            }
            if b[i] == b'-' && b.get(i + 1) == Some(&b'-') {
                i += b[i..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - i);
                continue;
            }
            i += 1;
            if b[i - 1] == b'\n' {
                out += &s[from..i];
                out += "  ";
                from = i;
            }
        }
        out + &s[from..b.len()]
    }

    /// A function or a text of the engine, its arguments in their places.
    pub fn called(&self, c: &Call, a: &[String]) -> String {
        // the engine gets a constant as it was written: some of its functions take nothing else
        let a: Vec<String> = a.iter().enumerate().map(|(i, v)| c.args.get(i).filter(|_| c.native().is_some()).and_then(|x| self.constant(x)).unwrap_or(v.clone())).collect();
        if c.text.is_empty() {
            let name = c.native().map_or(c.name.as_str(), |n| n.1);
            return format!("{name}({}{})", if c.distinct { "DISTINCT " } else { "" }, a.join(", "));
        }
        let text: String = c.text.iter().enumerate().map(|(i, t)| t.clone() + &a.get(i).map(|a| tight(a)).unwrap_or_default()).collect();
        // a comment would swallow what follows
        if text.contains("--") { text + "\n" } else { text }
    }

    fn constant(&self, x: &X) -> Option<String> {
        match &x.e {
            E::Text(t) => Some(self.d.text(t)),
            E::Bool(b) => Some(b.to_string()),
            E::Null => Some("NULL".into()),
            _ => bare_number(x),
        }
    }

    /// The same as a value: nothing of it can be torn apart.
    fn own_value(&self, c: &Call, a: &[String]) -> String {
        let v = self.called(c, a);
        if c.text.is_empty() { v } else { tight(&v) }
    }

    /// A function of this language, or one of the engine.
    pub fn calls(&self, c: &Call, a: &[String], ty: &dyn Fn(usize) -> Ty) -> String {
        if c.native().is_some() { self.own_value(c, a) } else { self.function(&c.name, a, ty) }
    }

    /// Which of two is larger when one of them is missing? Nobody knows. The engines leave the missing one out and say nothing.
    pub fn both_there(&self, c: &Call, a: &[String], v: String, gone: &dyn Fn(&X) -> bool) -> String {
        if !matches!(c.name.as_str(), "greatest" | "least") {
            return v;
        }
        let ask: Vec<String> = c.args.iter().zip(a).filter(|(x, _)| !matches!(x.e, E::Date(_) | E::Text(_)) && bare_number(x).is_none() && gone(x)).map(|(_, a)| format!("{a} IS NULL")).collect();
        if ask.is_empty() { v } else { format!("CASE WHEN {} THEN NULL ELSE {v} END", ask.join(" OR ")) }
    }

    /// The rows that a text of SQL gives, as this run may see them.
    pub fn own_rows(&self, e: &'a Entity, own: &'a Own) -> Result<String> {
        let mut s = String::new();
        // with their rows in the place of the tables, `raw.orders.id` is orders.id
        let put = |t: &Told| !t.fixed && (self.news.contains_key(&t.name) || self.limits.contains_key(&(e.name.clone(), t.name.clone())));
        for p in &own.pieces {
            match p {
                Piece::Text(t) => s += t,
                Piece::Name(n, _) => s += n,
                Piece::Now => s += &self.present(),
                Piece::Column { written, short } => s += if own.pieces.iter().any(|p| matches!(p, Piece::Source(t) if put(t) && written.replace(['`', '"'], "").starts_with(&t.name))) { short } else { written },
                Piece::Source(t) if !put(t) => s += &t.written,
                Piece::Source(t) => {
                    let mut cond: Vec<String> = self.news.get(&t.name).map(|n| n.bound.clone()).into_iter().collect();
                    if let Some((by, keys)) = self.limits.get(&(e.name.clone(), t.name.clone())) {
                        let rows = crate::check::rows_of(self.p, &t.name).expect("a source");
                        cond.push(self.those(rows, by, keys)?);
                    }
                    s += &self.d.some_rows(&t.name, t.last, self.p.source(&t.name).is_some_and(|s| s.merges), &cond.join(" AND "));
                    s += &t.alias;
                }
                Piece::Rows(q) => {
                    let limit = q.each.as_ref().and_then(|n| self.limits.get(&(e.name.clone(), n.clone())));
                    let sql = match (limit, &q.each) {
                        (Some((by, keys)), Some(n)) => self.listed(q, self.entity(n), Some((by, keys)))?.sql,
                        _ => self.question(q, None)?.sql,
                    };
                    s += &format!("(\n{}\n)", self.indent(&sql));
                }
            }
        }
        Ok(s)
    }

    /// Of a source that a text follows: every row of the things that ever had one of these values. An order that has moved
    /// from one day to another belongs to both, and which of them is right only all of its rows say.
    fn those(&self, rows: &'a Entity, by: &[X], keys: &str) -> Result<String> {
        let v = by.iter().map(|x| self.plain(x, rows)).collect::<Result<Vec<_>>>()?;
        let among = self.d.among(&v, keys, by.iter().any(|x| self.nullable(x, rows)));
        if in_key(rows, by) {
            return Ok(among);
        }
        let key: Vec<String> = rows.key.iter().map(|k| q(k)).collect();
        let bound = self.news.get(&rows.name).map(|n| format!("{} AND ", n.bound)).unwrap_or_default();
        Ok(self.d.among(&key, &format!("(SELECT {} FROM {} WHERE {bound}{among})", key.join(", "), rows.name), rows.key.iter().any(|k| self.nullable(&at(rows.span, &[k]), rows))))
    }

    /// The text as a table.
    pub fn own_table(&self, own: &Own, text: &str) -> String {
        let word = self.d.about().word;
        self.d.own_table(&self.indent(text), own.engine == word, &self.p.session(word))
    }

    /// `a / b`, never between whole numbers; by zero it is nothing.
    pub fn over(&self, a: &str, b: &str, divisor: &X) -> String {
        match bare_number(divisor).filter(|n| n.parse::<f64>().is_ok_and(|n| n != 0.0)) {
            Some(n) => format!("{} / {}", self.d.real(a), if n.starts_with('-') { format!("({n})") } else { n }),
            None => format!("{} / nullif({b}, 0)", self.d.real(a)),
        }
    }

    /// Values of which one is taken.
    pub fn agree(&self, v: Vec<String>, all: &[&X], types: &[Ty]) -> Vec<String> {
        self.d.agree(v, &all.iter().map(|x| bare_number(x)).collect::<Vec<_>>(), types)
    }

    /// A time of arrival as a constant, by the type of its column.
    pub fn arrival(&self, s: &Source, v: &str) -> String {
        let ty = s.columns.iter().find(|c| Some(&c.name) == s.arrives.as_ref()).map_or("time", |c| c.ty.as_str());
        match ty {
            "int" => v.to_string(),
            "date" => self.d.day(v),
            _ => self.d.moment(v, v.split_once('.').map_or(0, |(_, d)| d.len())),
        }
    }

    pub fn entity(&self, name: &str) -> &'a Entity {
        self.p.entity(name).expect("checked")
    }

    pub fn info(&self, x: &X, e: &'a Entity) -> Result<crate::check::Info> {
        self.types.borrow_mut().value(kept(x.clone()), e)
    }

    /// "This row counts", for the entity and for the wholes it is a part of.
    pub fn counted(&self, e: &Entity) -> Option<X> {
        self.counted_in(e, "")
    }

    /// The same of a part where its own `whole` asks: what an order is made of does not hang on whether the order counts.
    pub fn counted_in(&self, e: &Entity, whole: &str) -> Option<X> {
        let mut all: Vec<X> = e.counts.iter().cloned().collect();
        for l in e.links.iter().filter(|l| l.whole && l.to != whole) {
            if let Some(w) = self.p.entity(&l.to).and_then(|w| self.counted(w)) {
                all.push(map_paths(&w, &|p| std::iter::once(l.name.clone()).chain(p.iter().cloned()).collect()));
            }
        }
        all.into_iter().reduce(|a, b| X { span: a.span, e: E::Bin("and", Box::new(a), Box::new(b)) })
    }

    pub fn node(&self, e: &str, need: &[&X]) -> Option<&Node> {
        let want: Vec<String> = need.iter().map(|x| canon(x)).collect();
        self.nodes.iter().filter(|n| n.entity == e && want.iter().all(|w| n.cols.iter().any(|c| canon(&c.x) == *w))).min_by_key(|n| n.level)
    }

    /// One SELECT with one row per row of `e`; `need` are its columns.
    pub fn rows(&self, e: &'a Entity, need: &[(String, X)], only: Option<&Only>) -> Result<String> {
        let refs: Vec<&X> = need.iter().map(|n| &n.1).collect();
        if !self.world
            && let Some(n) = self.node(&e.name, &refs)
        {
            // ClickHouse prefers an alias of the same SELECT to a column, so a column carries the name of its table
            let name = |x: &X| format!("t.{}", q(&n.cols.iter().find(|c| canon(&c.x) == canon(x)).expect("found").name));
            let mut cols: Vec<String> = need.iter().map(|(a, x)| if name(x) == format!("t.{}", q(a)) { name(x) } else { format!("{} AS {}", name(x), q(a)) }).collect();
            if cols.is_empty() {
                cols.push("1 AS one".into());
            }
            let filter = match only {
                Some(o) if o.cols.iter().all(|c| n.cols.iter().any(|k| canon(&k.x) == canon(c))) => {
                    format!("\nWHERE {}", self.d.among(&o.cols.iter().map(name).collect::<Vec<_>>(), &o.keys, o.cols.iter().any(|c| self.nullable(c, e))))
                }
                Some(_) => return self.compute(e, need, only, None),
                None => String::new(),
            };
            return Ok(format!("SELECT {}\nFROM {}{filter}", cols.join(", "), self.d.aliased(&self.rows_of(&n.table))));
        }
        self.compute(e, need, only, None)
    }

    /// May there be no value? Whatever comes from a partner may be missing, also when it must not: somebody may have said `--accept`.
    pub fn nullable(&self, x: &X, e: &Entity) -> bool {
        match &x.e {
            E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::IsNull(..) => false,
            E::Null => true,
            E::Path(p) if p.len() > 1 && p[0] == e.name && e.link(&p[0]).is_none() => self.nullable(&X { e: E::Path(p[1..].to_vec()), span: x.span }, e),
            E::Path(p) => match way(self.p, e, p) {
                Some(Found::Attr(a)) => self.nullable(&a.expr, e),
                Some(Found::Column(c)) => (c.optional || c.blank) && !matches!(c.means, Some(Means::Value(_))),
                Some(Found::Link(_)) => true,
                None => p != &["now"],
            },
            E::Else(a, b) => self.nullable(a, e) && self.nullable(b, e),
            E::Case(w, o) => o.as_ref().is_none_or(|o| self.nullable(o, e)) || w.iter().any(|w| self.nullable(&w.1, e)),
            E::Until(a, _, b, _) => self.nullable(a, e) || self.nullable(b, e),
            E::Bin("/", ..) => true,
            E::Call(c) if c.per.is_none() && matches!(c.name.as_str(), "day" | "week" | "month" | "quarter" | "year" | "hour" | "weekday" | "lower" | "upper" | "trim" | "text" | "abs" | "round" | "floor" | "ceil") => c.args.iter().any(|a| self.nullable(a, e)),
            E::Call(_) => true,
            _ => x.parts().into_iter().any(|p| self.nullable(p, e)),
        }
    }

    /// Does the value wait for a partner that may still come?
    pub fn waits(&self, x: &X, e: &'a Entity) -> bool {
        self.info(x, e).is_ok_and(|i| i.gaps.iter().any(|g| g.1 == Absent::Wait))
    }

    /// The same, always computed. `from` may name a stored relation of a lower round to start from.
    pub fn compute(&self, e: &'a Entity, need: &[(String, X)], only: Option<&Only>, from: Option<&Node>) -> Result<String> {
        self.computed(e, need, only, from, None)
    }

    /// `also`: a condition in SQL, over the base `t`.
    pub fn computed(&self, e: &'a Entity, need: &[(String, X)], only: Option<&Only>, from: Option<&Node>, also: Option<String>) -> Result<String> {
        let mut round = 0;
        for (_, x) in need {
            round = round.max(self.info(x, e)?.level);
        }
        let mut s = Scope { e, of: "t.", have: BTreeMap::new(), base: round == 0, cols: BTreeSet::new(), links: BTreeMap::new(), kids: BTreeMap::new(), counts: None, same: vec![] };
        let mut base = String::new();
        if round > 0 {
            // values over siblings need the siblings first
            let mut lower: Vec<X> = vec![];
            for (_, x) in need {
                self.below(x, e, round, &mut lower)?;
            }
            for k in &e.key {
                lower.push(at(e.span, &[k]));
            }
            if let Some(c) = self.counted(e) {
                lower.push(c);
            }
            let mut named: Vec<(String, X)> = vec![];
            for x in lower {
                if !named.iter().any(|(_, y)| canon(y) == canon(&x)) {
                    named.push((new_name(&x, &named), x));
                }
            }
            let node = from.or_else(|| self.node(&e.name, &named.iter().map(|n| &n.1).collect::<Vec<_>>())).filter(|_| !self.world);
            if let Some(n) = node {
                for c in &n.cols {
                    s.have.insert(canon(&c.x), c.name.clone());
                }
                base = self.rows_of(&n.table);
            } else {
                for (n, x) in &named {
                    s.have.insert(canon(x), n.clone());
                }
                base = format!("(\n{}\n)", self.indent(&self.compute(e, &named, None, None)?));
            }
        }
        // a row that does not count is there for those that find it, and takes no part in what is said over its siblings
        if round > 0
            && let Some(c) = self.counted(e)
        {
            s.counts = Some(self.value(&c, &mut s)?);
        }
        let mut cols = vec![];
        if self.world {
            cols.push("t.w__ AS w__".to_string());
        }
        for (a, x) in need {
            let v = self.value(x, &mut s)?;
            cols.push(format!("{v} AS {}", q(a)));
        }
        if cols.is_empty() {
            cols.push("1 AS one".into()); // only the number of rows is asked for
        }
        let mut filter: Vec<String> = also.into_iter().collect();
        let mut inner = None;
        if let Some(o) = only {
            let plain = round == 0 && o.cols.iter().all(|c| matches!(&c.e, E::Path(p) if p.len() == 1 && e.key.contains(&p[0]) && matches!(way(self.p, e, p), Some(Found::Column(_)))));
            if plain {
                inner = Some(o);
            } else {
                let c = o.cols.iter().map(|c| self.value(c, &mut s)).collect::<Result<Vec<_>>>()?;
                filter.push(self.d.among(&c, &o.keys, o.cols.iter().any(|c| self.nullable(c, e))));
            }
        }
        // joins first: their keys may need more columns of the base
        let mut joins = String::new();
        // a partner may be found by what another one says (the account of the item of a line): it comes after it, and all that is asked of either is known before
        let mut leans: BTreeMap<String, Vec<String>> = BTreeMap::new();
        while let Some(name) = s.links.keys().find(|k| !leans.contains_key(*k)).cloned() {
            let l = e.link(&name).expect("collected from a link");
            let others = std::mem::take(&mut s.links);
            for x in self.keys(l, l.span).iter().chain(&l.as_of) {
                self.value(x, &mut s)?;
            }
            let own = std::mem::replace(&mut s.links, others);
            leans.insert(name, own.keys().cloned().collect());
            own.into_iter().for_each(|(k, asked)| s.links.entry(k).or_default().extend(asked));
        }
        let mut done: Vec<String> = vec![];
        while let Some(name) = leans.iter().find(|(n, on)| !done.contains(n) && on.iter().all(|k| done.contains(k))).map(|l| l.0.clone()) {
            joins += &self.join(&name, &mut s)?;
            done.push(name);
        }
        let mut tables: Vec<String> = std::iter::once("t".into()).chain(done.iter().map(|n| format!("l_{n}"))).collect();
        for (child, calls) in std::mem::take(&mut s.kids) {
            tables.push(format!("k_{child}"));
            if round == 0 || s.base {
                s.cols.extend(e.key.iter().cloned());
            }
            // the rows below may know the key under another name
            let key: Vec<String> = e.key.iter().map(|k| q(s.have.get(&canon(&at(e.span, &[k]))).unwrap_or(k))).collect();
            joins += &self.kids(e, &child, &calls, &key)?;
        }
        if round == 0 {
            base = self.base(e, &mut s, inner)?;
        }
        if !s.same.is_empty() {
            base = format!("(SELECT *, {} FROM {})", s.same.join(", "), self.d.aliased(&base));
        }
        if joins.is_empty() {
            // `t.a AS a` says the same as `t.a`, but a join could bring a second `a`
            for c in &mut cols {
                if let Some((v, n)) = c.split_once(" AS ")
                    && v == format!("t.{n}")
                {
                    *c = v.to_string();
                }
            }
        }
        let from = self.d.aliased(&base);
        let apart = apart(&mut cols[self.world as usize..], &need.iter().map(|n| &n.0).collect::<Vec<_>>(), &tables);
        let mut sql = format!("SELECT {}\nFROM {from}{joins}", cols.join(",\n       "));
        if !filter.is_empty() {
            sql += &format!("\nWHERE {}", filter.join("\n  AND "));
        }
        Ok(match apart {
            None => sql,
            Some(list) => format!("SELECT {}{list}\nFROM (\n{}\n) AS t", if self.world { "w__, " } else { "" }, self.indent(&sql)),
        })
    }

    /// Everything of a lower round that `x` needs.
    pub fn below(&self, x: &X, e: &'a Entity, round: usize, out: &mut Vec<X>) -> Result<()> {
        if matches!(x.e, E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::Null) {
            return Ok(());
        }
        if self.info(x, e)?.level < round {
            out.push(x.clone());
            return Ok(());
        }
        if let E::Path(p) = &x.e {
            match way(self.p, e, p) {
                Some(Found::Attr(a)) => return self.below(&a.expr, e, round, out),
                Some(Found::Link(l)) => {
                    for k in self.keys(l, e.span).into_iter().chain(l.as_of.clone()) {
                        self.below(&k, e, round, out)?;
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        if let E::Call(c) = &x.e
            && c.per.is_none()
            && crate::check::first_name(x).is_some_and(|n| self.p.entity(&n).is_some() && find(self.p, e, &n).is_none())
        {
            return Ok(()); // the children are read by key, which is always there
        }
        for part in x.parts() {
            self.below(part, e, round, out)?;
        }
        Ok(())
    }

    /// The values of `e` that find the partner; without arguments the names are the same.
    pub fn keys(&self, l: &Link, span: Span) -> Vec<X> {
        if l.on.is_empty() { self.entity(&l.to).key.iter().map(|k| at(span, &[k])).collect() } else { l.on.clone() }
    }

    /// The key as it is read from the source: with `or null means 0` nothing and 0 are one thing.
    pub fn key_read(&self, e: &'a Entity) -> Vec<String> {
        e.key.iter().map(|k| self.plain(&at(e.span, &[k]), e).unwrap_or_else(|_| q(k))).collect()
    }

    /// The same as columns, each with its name.
    pub fn key_columns(&self, e: &'a Entity) -> String {
        e.key.iter().zip(self.key_read(e)).map(|(k, r)| if r == q(k) { r } else { format!("{r} AS {}", q(k)) }).collect::<Vec<_>>().join(", ")
    }

    fn base(&self, e: &'a Entity, s: &mut Scope<'a>, only: Option<&Only>) -> Result<String> {
        match &e.from {
            From::Source { name, latest, only: filter } => {
                let raw = if self.world { crate::world::world_name(name) } else { name.clone() };
                let mut check = filter.clone();
                if let Some(f) = &check {
                    columns_of(f, &mut s.cols);
                    if find(self.p, e, "now").is_none() {
                        s.cols.remove("now"); // the present time is no column
                    }
                }
                let restrict = only.map(|o| Ok(self.d.among(&o.cols.iter().map(|c| self.plain(c, e)).collect::<Result<Vec<_>>>()?, &o.keys, o.cols.iter().any(|c| self.nullable(c, e))))).transpose()?;
                let until = self.news.get(name).map(|n| n.bound.clone());
                let restrict = restrict.into_iter().chain(until).reduce(|a, b| format!("{a} AND {b}"));
                let w = if self.world { "w__, " } else { "" };
                let Some(latest) = latest else {
                    let cond: Vec<String> = restrict.into_iter().chain(check.take().map(|f| self.plain(&f, e)).transpose()?).collect();
                    if cond.is_empty() {
                        return Ok(raw);
                    }
                    return Ok(format!("(SELECT * FROM {raw} WHERE {})", cond.join(" AND ")));
                };
                let rest: Vec<&String> = s.cols.iter().filter(|c| !e.key.contains(c)).collect();
                let key: Vec<String> = e.key.iter().map(|k| q(k)).collect();
                let key = key.join(", ");
                let cond = restrict.map(|r| format!(" WHERE {r}")).unwrap_or_default();
                let after = check.map(|f| self.plain(&f, e)).transpose()?.map(|f| format!(" WHERE {f}")).unwrap_or_default();
                // versions of one thing share the key as it is read, not as it is stored
                let read = self.key_columns(e);
                let (raw, cond) = if read == key {
                    (raw, cond)
                } else {
                    let more: BTreeSet<&String> = rest.iter().copied().chain([latest]).filter(|c| !e.key.contains(c)).collect();
                    (format!("(SELECT {w}{read}{} FROM {raw}{cond}) AS read__", more.iter().map(|c| format!(", {}", q(c))).collect::<String>()), String::new())
                };
                if rest.is_empty() {
                    return Ok(format!("(SELECT DISTINCT {w}{key} FROM {raw}{cond})"));
                }
                let cols: Vec<String> = rest.iter().map(|c| q(c)).collect();
                let columns = self.p.source(name).into_iter().flat_map(|s| &s.columns).map(|c| &c.name);
                Ok(self.d.newest(&ours("newest", e.key.iter().chain(columns)), &format!("{w}{key}"), &cols, &q(latest), &format!("{raw}{cond}"), &after))
            }
            From::Pair { a, b, only: cond } => {
                // each side brings its key and what the condition asks of it
                let mut sides: Vec<(&'a Entity, &str, Vec<(String, X)>)> = vec![(self.entity(a), "p", vec![])];
                if b != "day" {
                    sides.push((self.entity(b), "r", vec![]));
                }
                for (side, _, need) in &mut sides {
                    need.extend(side.key.iter().map(|k| (k.clone(), at(e.span, &[k]))));
                    if let Some(c) = self.counted(side) {
                        need.push(("counts__".into(), c));
                    }
                }
                // an update names the days it wants: they need not be made
                let known = only.filter(|o| b == "day" && !self.world && o.cols.len() == e.key.len() && !e.key.iter().any(|k| self.nullable(&at(e.span, &[k]), e)));
                // a side's column seen from outside of the days that are made of it
                let mut outside: BTreeSet<(String, String)> = BTreeSet::new();
                let seen = |alias: &str, n: &str| ours(&format!("{alias}__{n}"), e.key.iter());
                let mut text = |x: &X, late: bool| -> Result<String> {
                    let marked = map_paths(x, &|p| if p.len() > 1 && p[0] == e.name { p[1..].to_vec() } else { p.to_vec() });
                    let mut s = Scope { e, of: "t.", have: BTreeMap::new(), base: true, cols: BTreeSet::new(), links: BTreeMap::new(), kids: BTreeMap::new(), counts: None, same: vec![] };
                    if late {
                        s.have.insert("day".into(), "d|day".into());
                    }
                    // values of a side become its columns
                    let mut paths = vec![];
                    paths_of(&marked, &mut paths);
                    for p in paths {
                        if let Some((side, alias, need)) = sides.iter_mut().find(|s| p.len() > 1 && s.0.name == p[0]) {
                            let y = at(x.span, &p[1..].iter().map(String::as_str).collect::<Vec<_>>());
                            let n = match need.iter().find(|(_, z)| canon(z) == canon(&y)) {
                                Some((n, _)) => n.clone(),
                                None => {
                                    need.push((new_name(&y, need), y));
                                    need.last().expect("just pushed").0.clone()
                                }
                            };
                            let _ = side;
                            s.have.insert(canon(&at(x.span, &p.iter().map(String::as_str).collect::<Vec<_>>())), format!("{alias}|{n}"));
                        }
                    }
                    let mut v = self.value(&marked, &mut s)?;
                    for (_, name) in &s.have {
                        let (alias, n) = name.split_once('|').expect("two parts");
                        let there = if alias == "d" {
                            if known.is_some() { "k.day".to_string() } else { "pairs.day".to_string() }
                        } else if late && known.is_none() {
                            outside.insert((alias.to_string(), n.to_string()));
                            format!("pairs.{}", q(&seen(alias, n)))
                        } else {
                            format!("{alias}.{}", q(n))
                        };
                        v = v.replace(&format!("t.{}", q(name)), &there);
                    }
                    Ok(v)
                };
                let mut conds = vec![];
                let mut late = vec![];
                let mut on = vec![];
                let mut days = None;
                if b == "day" {
                    let (from, to) = crate::check::days_between(cond).expect("checked");
                    days = Some((text(from, false)?, text(to, false)?));
                }
                for c in conjuncts(cond) {
                    if days.is_some() && speaks_of_day(c, e) {
                        if !matches!(&c.e, E::Between(d, ..) if matches!(&d.e, E::Path(p) if p == &["day"])) {
                            late.push(text(c, true)?);
                        }
                    } else {
                        // an equality of both sides is what a hash join wants
                        let v = text(c, false)?;
                        if matches!(&c.e, E::Bin("=", ..)) && v.contains("p.") && v.contains("r.") { &mut on } else { &mut conds }.push(v);
                    }
                }
                let mut from = vec![];
                for (side, alias, need) in &sides {
                    if need.iter().any(|n| n.0 == "counts__") {
                        conds.push(format!("{alias}.counts__"));
                    }
                    // an update asks for some pairs only: read the rows of a side that can be in them
                    let some = only.filter(|o| side.key.iter().all(|k| o.cols.iter().any(|c| canon(c) == *k))).map(|o| Only { cols: side.key.iter().map(|k| at(e.span, &[k])).collect(), keys: format!("(SELECT DISTINCT {} FROM {}) AS some_{alias}", side.key.iter().map(|k| q(k)).collect::<Vec<_>>().join(", "), o.keys) });
                    from.push(format!("(\n{}\n  ) AS {alias}", self.indent(&self.indent(&self.rows(side, need, some.as_ref())?))));
                }
                if self.world && from.len() > 1 {
                    on.insert(0, "p.w__ = r.w__".into());
                }
                let mut cols: Vec<String> = if self.world { vec!["p.w__ AS w__".into()] } else { vec![] };
                if let (Some(o), Some((lo, hi))) = (known, &days) {
                    // only days that somebody asked about: look whether they are in the span
                    let side = sides[0].0;
                    conds.push(format!("k.day BETWEEN {lo} AND {hi}"));
                    conds.extend(late);
                    let (cols, on): (Vec<String>, Vec<String>) = (e.key.iter().map(|k| format!("k.{0} AS {0}", q(k))).collect(), side.key.iter().map(|k| format!("p.{0} = k.{0}", q(k))).collect());
                    return Ok(format!("(\n  SELECT {}\n  FROM (SELECT DISTINCT * FROM {}) AS k INNER JOIN {} ON {}\n  WHERE {}\n)", cols.join(", "), o.keys, from[0], on.join(" AND "), conds.join(" AND ")));
                }
                for k in &e.key {
                    let side = sides.iter().find(|s| s.0.key.contains(k)).map(|s| s.1);
                    match (side, &days) {
                        (Some(alias), _) => cols.push(format!("{alias}.{0} AS {0}", q(k))),
                        (None, Some((lo, hi))) => cols.push(format!("{} AS day", self.d.each_day(lo, hi))),
                        _ => unreachable!("a key comes from a side"),
                    }
                }
                if let Some((lo, hi)) = &days {
                    conds.push(format!("{lo} <= {hi}"));
                }
                cols.extend(outside.iter().map(|(alias, n)| format!("{alias}.{} AS {}", q(n), q(&seen(alias, n)))));
                let mut sql = format!("SELECT {}\n  FROM {}\n  WHERE {}", cols.join(", "), if on.is_empty() { from.join(" CROSS JOIN ") } else { format!("{} ON {}", from.join(" INNER JOIN "), on.join(" AND ")) }, if conds.is_empty() { "true".into() } else { conds.join(" AND ") });
                let mut after = late;
                if let Some(o) = only {
                    let c: Vec<String> = o.cols.iter().map(|c| if let E::Path(p) = &c.e { format!("pairs.{}", q(&p[0])) } else { unreachable!() }).collect();
                    after.push(self.d.among(&c, &o.keys, o.cols.iter().any(|c| self.nullable(c, e))));
                }
                if !after.is_empty() {
                    let names: Vec<String> = self.world.then(|| "w__".to_string()).into_iter().chain(e.key.iter().map(|k| q(k))).collect();
                    sql = format!("SELECT {}\n  FROM (\n  {sql}\n  ) AS pairs WHERE {}", names.join(", "), after.join(" AND "));
                }
                Ok(format!("(\n  {sql}\n)"))
            }
            From::Sql { own, .. } if self.world => Ok(crate::world::foreign_name(&self.own_meaning(own))),
            From::Sql { own, .. } => {
                let rows = self.own_table(own, &self.own_rows(e, own)?);
                let Some(o) = only else { return Ok(rows) };
                let cols: Vec<String> = o.cols.iter().map(|c| if let E::Path(p) = &c.e { q(&p[0]) } else { unreachable!() }).collect();
                Ok(format!("(SELECT * FROM {rows} AS some__ WHERE {})", self.d.among(&cols, &o.keys, o.cols.iter().any(|c| self.nullable(c, e)))))
            }
        }
    }

    /// An expression over columns only, without a table name in front.
    pub fn plain(&self, x: &X, e: &'a Entity) -> Result<String> {
        self.of("", x, e)
    }

    /// The same with this in front of each column: `t.`
    pub fn of(&self, of: &'static str, x: &X, e: &'a Entity) -> Result<String> {
        let mut s = Scope { e, of, have: BTreeMap::new(), base: true, cols: BTreeSet::new(), links: BTreeMap::new(), kids: BTreeMap::new(), counts: None, same: vec![] };
        self.value(x, &mut s)
    }

    /// What the key of a partner is called beside its values.
    fn key_there(&self, to: &'a Entity, k: &str) -> String {
        ours(&format!("k_{k}"), known(self.p, to).iter())
    }

    /// What a value of a partner is called beside the others: `region.name` is `region__name`, if that can say nothing else.
    fn value_there(&self, to: &'a Entity, p: &[String]) -> String {
        let n = p.join("__");
        let clear = |s: &String| !s.contains("__") && !s.starts_with('_') && !s.ends_with('_');
        let other = || known(self.p, to).into_iter().chain(to.key.iter().map(|k| format!("k_{k}"))).any(|k| k.eq_ignore_ascii_case(&n));
        if p.len() == 1 || p.iter().all(clear) && !other() { n } else { format!("x_{}", &crate::show::fingerprint(&p.join("."))[..8]) }
    }

    fn join(&self, name: &str, s: &mut Scope<'a>) -> Result<String> {
        let l = s.e.link(name).expect("collected from a link");
        let to = self.entity(&l.to);
        let want = s.links[name].clone();
        let mut need: Vec<(String, X)> = to.key.iter().map(|k| (self.key_there(to, k), at(l.span, &[k]))).collect();
        need.extend(want);
        let mut on: Vec<String> = vec![];
        if self.world {
            on.push(format!("l_{name}.w__ = t.w__"));
        }
        let by = self.keys(l, l.span);
        let mut paths = vec![];
        by.iter().take(to.key.len() - 1).for_each(|x| paths_of(x, &mut paths));
        let alone = self.d.as_of_needs_column() && !self.world && l.as_of.is_some() && paths.is_empty();
        for (k, x) in to.key.iter().zip(by) {
            let mut v = self.value(&x, s)?;
            if alone {
                let c = format!("same{}__", s.same.len());
                s.same.push(format!("{v} AS {c}"));
                v = format!("t.{c}");
            }
            on.push(format!("l_{name}.{} = {v}", q(&self.key_there(to, k))));
        }
        let (rows, alias) = (self.indent(&self.rows(to, &need, None)?), format!("l_{name}"));
        Ok(match &l.as_of {
            Some(t) => self.d.as_of(&rows, &alias, &on, &self.value(t, s)?, &format!("{alias}.{}", q(&self.key_there(to, to.key.last().expect("a key"))))),
            None => format!("\nLEFT JOIN (\n{rows}\n) AS {alias} ON {}", on.join(" AND ")),
        })
    }

    /// Values summed up from the many rows of another entity.
    fn kids(&self, e: &'a Entity, child: &str, calls: &[(String, Call, bool)], key: &[String]) -> Result<String> {
        let c = self.entity(child);
        let l = c.links.iter().find(|l| l.to == e.name).expect("checked");
        let mut need: Vec<(String, X)> = vec![];
        let put = |x: &X, need: &mut Vec<(String, X)>| {
            if let Some((n, _)) = need.iter().find(|(_, y)| canon(y) == canon(x)) {
                return format!("c.{}", q(n));
            }
            let n = new_name(x, need);
            need.push((n.clone(), x.clone()));
            format!("c.{}", q(&n))
        };
        let fk: Vec<String> = self.keys(l, l.span).iter().map(|k| put(k, &mut need)).collect();
        let counts = self.counted_in(c, &e.name).map(|x| put(&x, &mut need));
        let mut outs = vec![];
        for (alias, call, waits) in calls {
            let call = Call { args: call.args.iter().map(|a| without(a, child)).collect(), filter: call.filter.as_ref().map(|f| without(f, child)), ..call.clone() };
            if *waits {
                let none: Vec<String> = call.args.iter().map(|a| format!("{} IS NULL", put(a, &mut need))).collect();
                let f = call.filter.as_ref().map(|f| format!(" AND {}", put(f, &mut need))).unwrap_or_default();
                outs.push(format!("count(*) FILTER (WHERE ({}){f}) AS {alias}", none.join(" OR ")));
                continue;
            }
            let ty = call.args.first().map_or(Ty::Unknown, |a| self.info(a, c).map_or(Ty::Unknown, |i| i.ty));
            outs.push(format!("{} AS {alias}", self.aggregate(&call, ty, &mut |x| Ok(put(x, &mut need)))?));
        }
        let (w, on) = if self.world { ("w__, ", format!("k_{child}.w__ = t.w__ AND ")) } else { ("", String::new()) };
        let keys: Vec<String> = fk.iter().enumerate().map(|(i, k)| format!("{k} AS fk{i}")).collect();
        let group: Vec<String> = fk.clone();
        let on = on + &key.iter().enumerate().map(|(i, k)| format!("k_{child}.fk{i} = t.{k}")).collect::<Vec<_>>().join(" AND ");
        let filter = counts.map(|c| format!("\n  WHERE {c}")).unwrap_or_default();
        Ok(format!(
            "\nLEFT JOIN (\n  SELECT {w}{}, {}\n  FROM (\n{}\n  ) AS c{filter}\n  GROUP BY {w}{}\n) AS k_{child} ON {on}",
            keys.join(", "),
            outs.join(", "),
            self.indent(&self.indent(&self.rows(c, &need, None)?)),
            group.join(", ")
        ))
    }

    /// One aggregate, `ty` is its type; `put` turns a row's value into a column of the rows below.
    fn aggregate(&self, c: &Call, ty: Ty, put: &mut dyn FnMut(&X) -> Result<String>) -> Result<String> {
        let filter = match &c.filter {
            Some(f) => format!(" FILTER (WHERE {})", put(f)?),
            None => String::new(),
        };
        let arg = match c.args.first() {
            Some(a) if !matches!(&a.e, E::Path(p) if p.is_empty()) => Some(put(a)?),
            _ => None,
        };
        let d = if c.distinct { "DISTINCT " } else { "" };
        if c.native().is_some() {
            let a = c.args.iter().map(|x| self.constant(x).map_or_else(|| put(x), Ok)).collect::<Result<Vec<_>>>()?;
            return Ok(self.own_value(c, &a) + &filter);
        }
        Ok(match (c.name.as_str(), arg) {
            ("count", None) => format!("count(*){filter}"),
            ("sum", Some(a)) => format!("coalesce(sum({a}){filter}, 0)"),
            // a pair is a value for the engines also when one half of it is missing
            ("count", Some(a)) if c.distinct && c.args.len() > 1 => {
                let all = std::iter::once(Ok(a)).chain(c.args[1..].iter().map(&mut *put)).collect::<Result<Vec<_>>>()?;
                let there = all.iter().map(|a| format!("{a} IS NOT NULL")).collect::<Vec<_>>().join(" AND ");
                let only = c.filter.as_ref().map(&mut *put).transpose()?.map(|f| format!("{f} AND ")).unwrap_or_default();
                format!("count(DISTINCT ({})) FILTER (WHERE {only}{there})", all.join(", "))
            }
            (n, Some(a)) => format!("{n}({d}{}){filter}", self.taken_from(n, a, ty)),
            (n, None) => format!("{n}(){filter}"),
        })
    }

    /// `case when`: a condition that nobody can answer, because something in it is missing, gives no value. SQL would take the
    /// next branch and say nothing. Each branch: its condition, may that be unanswered, its value.
    pub fn case(&self, whens: Vec<(String, bool, String)>, other: Option<String>) -> String {
        let last = whens.len();
        let mut out = String::from("CASE");
        for (i, (c, open, v)) in whens.into_iter().enumerate() {
            out += &format!(" WHEN {c} THEN {v}");
            if open && (i + 1 < last || other.is_some()) {
                out += &format!(" WHEN ({c}) IS NULL THEN NULL");
            }
        }
        if let Some(v) = other {
            out += &format!(" ELSE {v}");
        }
        out + " END"
    }

    /// Which conditions may stay without an answer? Behind `when x is null then ...` there is an x.
    fn unanswered(&self, whens: &[(X, X)], e: &Entity) -> Vec<bool> {
        fn fill(x: &mut X, asked: &[String]) {
            if asked.contains(&canon(x)) {
                x.e = E::Bool(true);
            } else {
                x.parts_mut().into_iter().for_each(|p| fill(p, asked));
            }
        }
        let mut asked = vec![];
        whens.iter().map(|(c, _)| {
            let mut c = c.clone();
            fill(&mut c, &asked);
            if let E::IsNull(a, false) = &c.e {
                asked.push(canon(a));
            }
            self.nullable(&c, e)
        }).collect()
    }

    /// One value of one row.
    fn value(&self, x: &X, s: &mut Scope<'a>) -> Result<String> {
        if let Some(c) = s.have.get(&canon(x)) {
            return Ok(format!("{}{}", s.of, q(c)));
        }
        Ok(match &x.e {
            E::Num(n) => self.d.number(n),
            E::Text(t) => self.d.text(t),
            E::Date(d) => self.d.said_day(d),
            E::Bool(b) => b.to_string(),
            E::Null => "NULL".into(),
            E::Path(p) => self.path(p, x, s)?,
            E::Not(a) => format!("NOT ({})", self.value(a, s)?),
            E::Neg(a) => format!("-({})", self.value(a, s)?),
            E::Bin(op, a, b) => {
                // a sum of days is an engine matter
                let (va, vb) = (self.value(a, s)?, self.value(b, s)?);
                let ty = |x: &X| self.info(x, s.e).map_or(Ty::Unknown, |i| i.ty);
                match *op {
                    "/" => format!("({})", self.over(&va, &vb, b)),
                    "%" => self.d.rest(&va, &vb, [ty(a), ty(b)]),
                    "*" if [a, b].iter().all(|x| ty(x) == Ty::Dec) => self.d.product(&va, &vb),
                    "and" => format!("({va} AND {vb})"),
                    "or" => format!("({va} OR {vb})"),
                    "+" | "-" => self.d.days(op, &va, &vb, [ty(a), ty(b)]).unwrap_or_else(|| format!("({va} {op} {vb})")),
                    _ => self.compared(op, va, vb, [ty(a), ty(b)]),
                }
            }
            E::Else(a, b) => {
                let v = self.branches(&[a, b], s)?;
                format!("coalesce({}, {})", v[0], v[1])
            }
            E::Until(a, d, b, t) => {
                let limit = X { e: E::Date(d.clone()), span: x.span };
                let v = self.branches(&[a, b], s)?;
                let when = format!("{} < {}", self.value(t, s)?, self.value(&limit, s)?);
                self.case(vec![(when, self.nullable(t, s.e), v[0].clone())], Some(v[1].clone()))
            }
            E::Case(w, o) => {
                let all: Vec<&X> = w.iter().map(|w| &w.1).chain(o.as_deref()).collect();
                let v = self.branches(&all, s)?;
                let open = self.unanswered(w, s.e);
                let whens = w.iter().zip(&v).zip(open).map(|(((c, _), v), open)| Ok((self.value(c, s)?, open, v.clone()))).collect::<Result<_>>()?;
                self.case(whens, v.get(w.len()).cloned())
            }
            E::In(a, l, not, _) => {
                // numbers stay as they are written: a list of decimals does not fit a column of floats
                let l = l.iter().map(|v| bare_number(v).map_or_else(|| self.value(v, s), Ok)).collect::<Result<Vec<_>>>()?;
                format!("({}{} IN ({}))", self.value(a, s)?, if *not { " NOT" } else { "" }, l.join(", "))
            }
            E::Between(a, b, c) => {
                let ty = [a, b, c].map(|x| self.info(x, s.e).map_or(Ty::Unknown, |i| i.ty));
                self.between([self.value(a, s)?, self.value(b, s)?, self.value(c, s)?], ty)
            }
            E::IsNull(a, not) => format!("({} IS {}NULL)", self.value(a, s)?, if *not { "NOT " } else { "" }),
            E::Like(a, b, not) => self.d.like(&self.value(a, s)?, *not, &self.value(b, s)?),
            E::Call(c) => {
                if let Some((per, order)) = &c.per {
                    return self.window(c, per, order, s);
                }
                if c.gathers() {
                    let child = crate::check::first_name(x).expect("checked");
                    let waits = c.args.iter().any(|a| self.waits(&without(a, &child), self.entity(&child)));
                    let list = s.kids.entry(child.clone()).or_default();
                    let mut put = |waits: bool| {
                        let alias = format!("a{}", list.len());
                        list.push((alias.clone(), (**c).clone(), waits));
                        format!("k_{child}.{alias}")
                    };
                    let v = put(false);
                    let v = if matches!(c.name.as_str(), "sum" | "count") { format!("coalesce({v}, 0)") } else { v };
                    let v = if c.name == "sum" && self.info(x, s.e)?.ty == Ty::Int { self.d.whole_sum(&v) } else { v };
                    // a total is not known before all of its parts are
                    return Ok(if waits { format!("CASE WHEN coalesce({}, 0) = 0 THEN {v} END", put(true)) } else { v });
                }
                if c.name == "split" {
                    return self.value(&c.args[2], s);
                }
                if let ("hours" | "minutes" | "seconds", [X { e: E::Bin("-", a, b), .. }]) = (c.name.as_str(), &c.args[..]) {
                    let (later, earlier) = (self.value(a, s)?, self.value(b, s)?);
                    let n = self.d.seconds(&earlier, &later);
                    return Ok(match c.name.as_str() {
                        "hours" => format!("({} / 3600)", self.d.real(&n)),
                        "minutes" => format!("({} / 60)", self.d.real(&n)),
                        _ => n,
                    });
                }
                let args = if matches!(c.name.as_str(), "greatest" | "least") { self.branches(&c.args.iter().collect::<Vec<_>>(), s)? } else { c.args.iter().map(|a| self.value(a, s)).collect::<Result<Vec<_>>>()? };
                let ty = |i: usize| c.args.get(i).and_then(|a| self.info(a, s.e).ok()).map_or(Ty::Unknown, |i| i.ty);
                self.both_there(c, &args, self.calls(c, &args, &ty), &|x| self.nullable(x, s.e))
            }
        })
    }

    fn branches(&self, all: &[&X], s: &mut Scope<'a>) -> Result<Vec<String>> {
        let types: Vec<Ty> = all.iter().map(|x| self.info(x, s.e).map(|i| i.ty)).collect::<Result<_>>()?;
        let v = all.iter().map(|x| self.value(x, s)).collect::<Result<Vec<_>>>()?;
        Ok(self.agree(v, all, &types))
    }

    /// A point in time, always written in UTC.
    pub fn moment(&self, t: &str) -> String {
        self.d.moment(t, 3)
    }

    /// The time of this run.
    fn present(&self) -> String {
        match &self.p.clock {
            Some((t, c)) => format!("(SELECT {} FROM {})", q(c), if self.world { crate::world::world_name(t) } else { t.clone() }),
            None if self.world => format!("(SELECT now FROM {})", crate::world::world_name("now")),
            None => self.moment(&self.p.now),
        }
    }

    /// A value over a row that already has the values `have`; nothing if it needs more than them.
    pub fn value_over(&self, x: &X, e: &'a Entity, have: BTreeMap<String, String>) -> Option<String> {
        let mut s = Scope { e, of: "t.", have, base: false, cols: BTreeSet::new(), links: BTreeMap::new(), kids: BTreeMap::new(), counts: None, same: vec![] };
        let v = self.value(x, &mut s).ok()?;
        (s.links.is_empty() && s.kids.is_empty() && !v.contains(" OVER (")).then_some(v)
    }

    fn path(&self, p: &[String], x: &X, s: &mut Scope<'a>) -> Result<String> {
        if p == ["now"] && find(self.p, s.e, "now").is_none() {
            return Ok(self.present());
        }
        // a question may say the name of its own entity
        if p.len() > 1 && p[0] == s.e.name && s.e.link(&p[0]).is_none() {
            return self.value(&X { e: E::Path(p[1..].to_vec()), span: x.span }, s);
        }
        match way(self.p, s.e, p) {
            Some(Found::Attr(a)) => {
                let v = self.value(&a.expr, s)?;
                Ok(if v.contains(' ') && !v.starts_with('(') && !v.starts_with("coalesce(") { format!("({v})") } else { v })
            }
            Some(Found::Link(l)) => {
                let (rest, to) = (X { e: E::Path(p[1..].to_vec()), span: x.span }, self.entity(&l.to));
                let alias = self.value_there(to, &p[1..]);
                s.links.entry(l.name.clone()).or_default().insert(alias.clone(), rest);
                let v = format!("l_{}.{}", l.name, q(&alias));
                // a partner that is too old is not there
                match (&l.as_of, l.oldest.flatten()) {
                    (Some(t), Some(days)) => {
                        let key = to.key.last().expect("a key");
                        let whole = [self.info(&at(l.span, &[key]), to)?.ty, self.info(t, s.e)?.ty].iter().all(|t| *t == Ty::Date);
                        Ok(format!("CASE WHEN {} THEN {v} END", self.d.within(&format!("l_{}.{}", l.name, q(&self.key_there(to, key))), &self.value(t, s)?, days, whole)))
                    }
                    _ => Ok(v),
                }
            }
            _ if s.base => {
                s.cols.insert(p[0].clone());
                let mut c = format!("{}{}", s.of, q(&p[0]));
                if let Some(Found::Column(k)) = way(self.p, s.e, p) {
                    if k.blank && !matches!(s.e.from, From::Sql { .. }) {
                        c = format!("nullif({c}, '')");
                    }
                    if let Some(Means::Value(x)) = &k.means {
                        c = format!("coalesce({c}, {})", self.value(x, s)?);
                    }
                }
                Ok(c)
            }
            _ => Err(Fault::new(x.span, format!("`{}` was not kept for the next round (a gap of this prototype)", p.join(".")))),
        }
    }

    /// A value over the siblings that share `per`. Rows that do not count are not siblings.
    fn window(&self, c: &Call, per: &[X], order: &[(X, bool)], s: &mut Scope<'a>) -> Result<String> {
        let mut part = per.iter().map(|x| self.value(x, s)).collect::<Result<Vec<_>>>()?;
        if self.world {
            part.insert(0, "t.w__".into());
        }
        let counts = s.counts.clone();
        part.extend(counts.clone());
        let mut over = format!("PARTITION BY {}", part.join(", "));
        let home = s.e;
        let ty = |x: &X| self.info(x, home).map_or(Ty::Unknown, |i| i.ty);
        if !order.is_empty() {
            let mut o = order.iter().map(|(x, down)| Ok(self.d.sorted(&self.in_order([self.value(x, s)?], [ty(x)]).concat(), *down))).collect::<Result<Vec<_>>>()?;
            // of two siblings with one time the key decides, or every refresh could choose another one
            let place = |n: &str| ["rank", "dense_rank", "denserank", "percent_rank", "percentrank", "cume_dist"].contains(&n.to_lowercase().as_str());
            if matches!(c.name.as_str(), "row" | "next" | "previous" | "first" | "last") || c.native().is_some_and(|n| !place(n.1)) {
                for k in s.e.key.iter().map(|k| at(order[0].0.span, &[k])).filter(|k| !order.iter().any(|(x, _)| canon(x) == canon(k))) {
                    o.extend(self.in_order([self.value(&k, s)?], [ty(&k)]));
                }
            }
            over += &format!(" ORDER BY {}", o.join(", "));
        }
        let arg = c.args.first().map(|a| self.value(a, s)).transpose()?;
        let arg = match (&c.filter, arg) {
            (Some(f), Some(a)) => Some(format!("CASE WHEN {} THEN {a} END", self.value(f, s)?)),
            (Some(f), None) => Some(format!("CASE WHEN {} THEN 1 END", self.value(f, s)?)),
            (None, a) => a,
        };
        // what waits among the siblings makes their total, and their order, wait as well
        let carries = matches!(c.name.as_str(), "next" | "previous" | "first" | "last"); // says itself that it is missing
        let late: Vec<&X> = c.args.iter().filter(|_| !carries).chain(order.iter().map(|o| &o.0)).filter(|x| self.waits(x, s.e)).collect();
        let mut unknown = late.into_iter().map(|x| Ok(format!("{} IS NULL", self.value(x, s)?))).collect::<Result<Vec<_>>>()?.join(" OR ");
        if let (Some(f), false) = (&c.filter, unknown.is_empty()) {
            unknown = format!("({unknown}) AND {}", self.value(f, s)?);
        }
        let mut asked: Vec<String> = counts.into_iter().collect();
        if !unknown.is_empty() {
            asked.push(format!("count(CASE WHEN {unknown} THEN 1 END) OVER (PARTITION BY {}) = 0", part.join(", ")));
        }
        let wait = |v: String| if asked.is_empty() { v } else { format!("CASE WHEN {} THEN {v} END", asked.join(" AND ")) };
        let a = arg.unwrap_or_default();
        if c.native().is_some() {
            let all = c.args.iter().map(|a| self.value(a, s)).collect::<Result<Vec<_>>>()?;
            let filter = c.filter.as_ref().map(|f| self.value(f, s)).transpose()?.map(|f| format!(" FILTER (WHERE {f})")).unwrap_or_default();
            return Ok(wait(format!("{}{filter} OVER ({over})", self.called(c, &all))));
        }
        Ok(wait(match c.name.as_str() {
            "next" => self.d.neighbour(true, &a, &over),
            "previous" => self.d.neighbour(false, &a, &over),
            "row" => format!("row_number() OVER ({over})"),
            "rank" => format!("rank() OVER ({over})"),
            "first" => format!("first_value({a}) OVER ({over} ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)"),
            "last" => format!("last_value({a}) OVER ({over} ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)"),
            "count" if a.is_empty() => format!("count(*) OVER ({over})"),
            "count" if c.distinct => self.d.different(&a, &over),
            n => {
                let of = c.args.first().map_or(Ty::Unknown, ty);
                let v = format!("{n}({}{}) OVER ({over})", if c.distinct { "DISTINCT " } else { "" }, self.taken_from(n, a, of));
                match n {
                    "sum" if of == Ty::Int => self.d.whole_sum(&v),
                    "avg" => self.d.average(&v),
                    _ => v,
                }
            }
        }))
    }

    /// A function of this language.
    pub fn function(&self, name: &str, a: &[String], ty: &dyn Fn(usize) -> Ty) -> String {
        let zone = self.p.zone.as_deref().unwrap_or("UTC");
        // a moment becomes a day in the zone of the project
        let day = || a.first().map_or(String::new(), |x| if ty(0) == Ty::Time { self.d.day_of(x, Some(zone)) } else { x.clone() });
        match (name, Fun::named(name)) {
            ("day", _) => day(),
            ("week" | "month" | "quarter" | "year", _) => self.d.begin(name, &day()),
            (_, Some(Fun::Weekday)) => self.d.function(Fun::Weekday, &[day()], ty, zone),
            (_, Some(f @ (Fun::Greatest | Fun::Least))) if (0..a.len()).any(|i| ty(i) == Ty::Text) => self.d.function(f, &a.iter().map(|a| self.d.by_bytes(a)).collect::<Vec<_>>(), ty, zone),
            (_, f) => self.d.function(f.unwrap_or_else(|| panic!("`{name}` is no function of the language")), a, ty, zone),
        }
    }

    /// `coalesce(sum(x), 0)` and so on are over rows of `home`; a question may need rows of several entities.
    pub fn question(&self, question: &'a Question, only: Option<&str>) -> Result<Asked> {
        if crate::groups::asks(question) {
            return self.over_groups(question);
        }
        let root = self.types.borrow().root(question)?;
        if question.each.is_some() {
            return self.listing(question, root.expect("found"));
        }
        let place = |x: &X, home: &'a Entity| self.types.borrow().place(x, home, root);
        let names: Vec<String> = question.by.iter().enumerate().map(|(i, d)| d.name.clone().unwrap_or_else(|| said(&d.expr, i))).collect();
        let mut leaves: Vec<Leaf> = vec![];
        let mut finals = vec![];
        for (i, item) in question.items.iter().enumerate() {
            let v = self.number(&item.expr, None, &mut leaves)?;
            let ty = self.types.borrow_mut().number(kept(item.expr.clone()), None)?.ty;
            finals.push((item.name.clone().unwrap_or_else(|| said(&item.expr, i)), v, ty));
        }
        let having = question.having.as_ref().map(|h| self.number(h, None, &mut leaves)).transpose()?;
        // no word of ours is called like a column that is shown
        let shown: Vec<String> = names.iter().chain(finals.iter().map(|f| &f.0)).cloned().collect();
        let own = |word: String| ours(&word, shown.iter());
        let (d, m, last, here) = (|i: usize| own(format!("d{i}")), |i: usize| own(format!("m{i}")), own("v".into()), own("here".into()));
        // one part per entity whose rows are counted; `at last` needs a part of its own
        let mut parts: Vec<(String, Vec<usize>, Option<String>)> = vec![];
        for (i, l) in leaves.iter().enumerate() {
            let special = l.call.at_last.as_ref().map(|_| canon(&X { e: E::Call(Box::new(l.call.clone())), span: question.span }));
            match parts.iter_mut().find(|p| p.0 == l.home && p.2 == special) {
                Some(p) => p.1.push(i),
                None => parts.push((l.home.clone(), vec![i], special)),
            }
        }
        // a group exists where the root has a row; the root's part is needed even if it has no number
        let mut rooted = root.is_some_and(|r| parts.iter().any(|p| p.0 == r.name && p.2.is_none()));
        for home in parts.iter().map(|p| &p.0) {
            // the nights of a booking have days of their own: a day with nights is there although nobody booked on it
            if let Some(r) = root.filter(|r| r.name != *home)
                && let Ok(way) = crate::check::route(self.p, home, &r.name)
            {
                for d in &question.by {
                    let far = map_paths(&place(&d.expr, r)?, &|p| way.iter().chain(p).cloned().collect());
                    rooted &= canon(&far) == canon(&place(&d.expr, self.entity(home))?);
                }
            }
        }
        let single = parts.len() == 1;
        let mut texts = vec![];
        let mut reads = vec![];
        for (home, ids, special) in &parts {
            let e = self.entity(home);
            let mut need: Vec<(String, X)> = vec![];
            let put = |x: &X, need: &mut Vec<(String, X)>| {
                if let Some((n, _)) = need.iter().find(|(_, y)| canon(y) == canon(x)) {
                    return format!("t.{}", q(n));
                }
                let n = new_name(x, need);
                need.push((n.clone(), x.clone()));
                format!("t.{}", q(&n))
            };
            let dims: Vec<String> = question.by.iter().map(|d| Ok(put(&place(&d.expr, e)?, &mut need))).collect::<Result<_>>()?;
            let mut cond = vec![];
            if let Some(c) = self.counted(e) {
                cond.push(put(&c, &mut need));
            }
            if let Some(f) = &question.only {
                cond.push(put(&place(f, e)?, &mut need));
            }
            if let Some(k) = only {
                let nulls = question.by.iter().any(|d| place(&d.expr, e).is_ok_and(|x| self.nullable(&x, e)));
                cond.push(self.d.among(&dims, k, nulls));
            }
            let mut aggregates = vec![];
            let w = if self.world { "w__, " } else { "" };
            let body = if special.is_some() {
                let l = &leaves[ids[0]];
                let (time, per) = l.call.at_last.as_ref().expect("special");
                let v = l.call.args.first().filter(|a| !matches!(&a.e, E::Path(p) if p.is_empty())).map_or("1".to_string(), |a| put(a, &mut need));
                let [t] = self.in_order([put(time, &mut need)], [self.info(time, e)?.ty]);
                let per: Vec<String> = per.iter().map(|p| put(p, &mut need)).collect();
                if let Some(f) = &l.call.filter {
                    cond.push(put(f, &mut need));
                }
                // the last count, also when it says "unknown": a bare arg_max would revive the one before
                let max = self.d.latest(&v, &t);
                let cond = if cond.is_empty() { String::new() } else { format!("\n  WHERE {}", cond.join(" AND ")) };
                let groups: Vec<String> = dims.iter().chain(&per).cloned().collect();
                let (outer, inner): (Vec<String>, Vec<String>) = dims.iter().enumerate().map(|(i, x)| (d(i), format!("{x} AS {}", d(i)))).unzip();
                aggregates.extend(ids.iter().map(|i| (*i, if leaves[*i].waits { format!("count(*) FILTER (WHERE {last} IS NULL)") } else if l.call.native().is_some() { self.own_value(&l.call, std::slice::from_ref(&last)) } else { format!("{}({}{})", l.call.name, if l.call.distinct { "DISTINCT " } else { "" }, self.taken_from(&l.call.name, last.clone(), l.ty)) })));
                let rows = self.indent(&self.indent(&self.rows(e, &need, None)?));
                (
                    format!("(\n  SELECT {w}{}{max} AS {last}\n  FROM (\n{rows}\n  ) AS t{cond}\n  GROUP BY {w}{}\n) AS t", inner.iter().map(|i| format!("{i}, ")).collect::<String>(), groups.join(", ")),
                    outer,
                    String::new(),
                )
            } else {
                for i in ids {
                    let l = &leaves[*i];
                    let text = if l.waits {
                        let none: Vec<String> = l.call.args.iter().map(|a| format!("{} IS NULL", put(a, &mut need))).collect();
                        let none = if none.len() == 1 { none.concat() } else { format!("({})", none.join(" OR ")) };
                        let f = l.call.filter.as_ref().map(|f| format!(" AND {}", put(f, &mut need))).unwrap_or_default();
                        format!("count(*) FILTER (WHERE {none}{f})")
                    } else {
                        self.aggregate(&l.call, l.ty, &mut |x| Ok(put(x, &mut need)))?
                    };
                    aggregates.push((*i, text));
                }
                let cond = if cond.is_empty() { String::new() } else { format!("\nWHERE {}", cond.join(" AND ")) };
                (format!("(\n{}\n) AS t", self.indent(&self.rows(e, &need, None)?)), dims.clone(), cond)
            };
            reads.push(Read { home: home.clone(), dims: question.by.iter().map(|d| place(&d.expr, e)).collect::<Result<_>>()?, need: need.iter().map(|n| n.1.clone()).collect() });
            texts.push((body, aggregates, root.is_some_and(|r| *home == r.name) && special.is_none()));
        }
        let cast = |v: &str, ty: Ty| self.d.cast(v, ty);
        let w = if self.world { "w__, " } else { "" };
        let sql = if single {
            let ((from, dims, cond), aggregates, _) = &texts[0];
            let fill = |s: &str| {
                let mut s = s.to_string();
                for (i, a) in aggregates {
                    s = s.replace(&format!("⟨{i}⟩"), a);
                }
                s
            };
            let mut cols: Vec<String> = dims.iter().zip(&names).map(|(d, n)| if *d == format!("t.{}", q(n)) { d.clone() } else { format!("{d} AS {}", q(n)) }).collect();
            cols.extend(finals.iter().map(|(n, v, t)| format!("{} AS {}", cast(&fill(v), *t), q(n))));
            let group = if dims.is_empty() && !self.world { String::new() } else { format!("\nGROUP BY {}", [if self.world { vec!["w__".to_string()] } else { vec![] }, dims.clone()].concat().join(", ")) };
            let groups = |h: String| names.iter().zip(dims).fold(h, |h, (n, d)| h.replace(&format!("⦃{n}⦄"), d));
            let having = having.map(|h| format!("\nHAVING {}", groups(fill(&h)))).unwrap_or_default();
            format!("SELECT {w}{}\nFROM {from}{cond}{group}{having}", cols.join(",\n       "))
        } else {
            // several entities: each part aggregates its own rows, then the groups meet
            let mut arms = vec![];
            let mut all: Vec<usize> = (0..leaves.len()).collect();
            all.sort();
            for ((from, dims, cond), aggregates, is_root) in &texts {
                let mut cols: Vec<String> = dims.iter().enumerate().map(|(i, x)| format!("{x} AS {}", d(i))).collect();
                for i in &all {
                    let (own, ty) = (aggregates.iter().find(|a| a.0 == *i).map(|a| a.1.as_str()), leaves[*i].ty);
                    let v = if ty == Ty::Unknown { self.d.carried(own) } else { own.map_or_else(|| self.d.nothing(ty), |a| cast(a, ty)) };
                    cols.push(format!("{v} AS {}", m(*i)));
                }
                cols.push(format!("{} AS {here}", if *is_root || !rooted { "count(*)" } else { "0" }));
                let group = if dims.is_empty() && !self.world { String::new() } else { format!("\nGROUP BY {}", [if self.world { vec!["w__".to_string()] } else { vec![] }, dims.clone()].concat().join(", ")) };
                arms.push(format!("SELECT {w}{}\nFROM {from}{cond}{group}", cols.join(", ")));
            }
            let fill = |s: &str| {
                let mut s = s.to_string();
                for (i, l) in leaves.iter().enumerate() {
                    let v = match (l.zero, l.ty) {
                        (true, _) => format!("coalesce(max({}), 0)", m(i)),
                        (_, Ty::Unknown) => self.d.taken(&m(i)),
                        _ => format!("max({})", m(i)),
                    };
                    s = s.replace(&format!("⟨{i}⟩"), &v);
                }
                s
            };
            let mut cols: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{} AS {}", d(i), q(n))).collect();
            cols.extend(finals.iter().map(|(n, v, t)| format!("{} AS {}", cast(&fill(v), *t), q(n))));
            let keys: Vec<String> = (if self.world { vec!["w__".to_string()] } else { vec![] }).into_iter().chain((0..names.len()).map(d)).collect();
            let group = if keys.is_empty() { String::new() } else { format!("\nGROUP BY {}", keys.join(", ")) };
            let groups = |h: String| names.iter().enumerate().fold(h, |h, (i, n)| h.replace(&format!("⦃{n}⦄"), &d(i)));
            // a total of everything is there also when there is nothing
            let there = (!keys.is_empty()).then(|| format!("sum({here}) > 0"));
            let having: Vec<String> = there.into_iter().chain(having.map(|h| groups(fill(&h)))).collect();
            let having = if having.is_empty() { String::new() } else { format!("\nHAVING {}", having.join(" AND ")) };
            format!("SELECT {w}{}\nFROM (\n{}\n) AS u{group}{having}", cols.join(",\n       "), self.indent(&arms.join("\nUNION ALL\n")))
        };
        Ok(Asked { sql, dims: names, numbers: finals.into_iter().map(|f| f.0).collect(), reads })
    }

    /// `... of each order`: the rows that count.
    fn listing(&self, question: &'a Question, e: &'a Entity) -> Result<Asked> {
        self.listed(question, e, None)
    }

    /// The same, `limit`: only rows with values that are in a table.
    fn listed(&self, question: &'a Question, e: &'a Entity, limit: Option<(&Vec<X>, &String)>) -> Result<Asked> {
        let items = self.types.borrow().listed_items(question, e);
        let mut need: Vec<(String, X)> = items.into_iter().map(|i| (i.name.expect("named"), i.expr)).collect();
        let numbers: Vec<String> = need.iter().map(|n| n.0.clone()).collect();
        let mut cond = vec![];
        for (n, x) in [("counts__", self.counted(e)), ("only__", question.only.clone())] {
            if let Some(x) = x {
                need.push((n.into(), x));
                cond.push(n.to_string());
            }
        }
        if let Some((by, keys)) = limit {
            let names: Vec<String> = (0..by.len()).map(|i| format!("by{i}__")).collect();
            need.extend(names.iter().cloned().zip(by.iter().cloned()));
            cond.push(self.d.among(&names, keys, by.iter().any(|x| self.nullable(x, e))));
        }
        let rows = self.rows(e, &need, None)?;
        let cols: Vec<String> = numbers.iter().map(|n| q(n)).collect();
        let sql = if cond.is_empty() { rows } else { format!("SELECT {}{}\nFROM (\n{}\n) AS t\nWHERE {}", if self.world { "w__, " } else { "" }, cols.join(", "), self.indent(&rows), cond.join(" AND ")) };
        Ok(Asked { sql, dims: vec![], numbers, reads: vec![Read { home: e.name.clone(), dims: vec![], need: need.into_iter().map(|n| n.1).collect() }] })
    }

    /// An expression over numbers, with `⟨i⟩` where aggregate number i goes.
    fn number(&self, x: &X, home: Option<&str>, leaves: &mut Vec<Leaf>) -> Result<String> {
        let mut leaf = |call: Call, home: &str, waits: bool| -> Result<String> {
            let id = canon(&X { e: E::Call(Box::new(call.clone())), span: x.span });
            let whole = X { e: E::Call(Box::new(call.clone())), span: x.span };
            let ty = if waits { Ty::Int } else { self.types.borrow_mut().number(kept(whole), self.p.entity(home))?.ty };
            let zero = waits || call.name == "count" || (call.name == "sum" && call.at_last.is_none());
            let i = leaves.iter().position(|l| l.home == home && l.waits == waits && l.id == id).unwrap_or_else(|| {
                leaves.push(Leaf { home: home.to_string(), call, waits, ty, zero, id });
                leaves.len() - 1
            });
            Ok(format!("⟨{i}⟩"))
        };
        match &x.e {
            E::Path(p) if p.len() == 1 => {
                let m = self.p.measure(&p[0]).ok_or_else(|| Fault::new(x.span, format!("there is no number `{}`", p[0])))?;
                let h = if m.entity.is_empty() { home } else { Some(m.entity.as_str()) };
                let v = self.number(&m.expr, h, leaves)?;
                Ok(if v.contains(' ') { format!("({v})") } else { v })
            }
            E::Call(c) if c.name == "waiting" => {
                let mut inner = vec![];
                self.number(&c.args[0], home, &mut inner)?;
                // every row once, however many of its values wait
                let mut by_home: Vec<(String, Vec<Call>)> = vec![];
                for l in inner {
                    let e = self.entity(&l.home);
                    if l.call.args.iter().any(|a| self.waits(a, e)) {
                        match by_home.iter_mut().find(|h| h.0 == l.home) {
                            Some(h) => h.1.push(l.call),
                            None => by_home.push((l.home, vec![l.call])),
                        }
                    }
                }
                let mut counts = vec![];
                for (h, calls) in by_home {
                    let said = |c: &Call| canon(&X { e: E::Call(Box::new(Call { name: String::new(), args: c.args.clone(), filter: c.filter.clone(), ..Call::default() })), span: x.span });
                    let mut seen = BTreeSet::new();
                    let calls: Vec<Call> = calls.into_iter().filter(|c| seen.insert(said(c))).collect();
                    if let [one] = &calls[..] {
                        counts.push(leaf(one.clone(), &h, true)?);
                        continue;
                    }
                    let bin = |op, a, b| X { span: x.span, e: E::Bin(op, Box::new(a), Box::new(b)) };
                    let any = calls.into_iter().map(|c| {
                        let none = c.args.iter().map(|a| X { span: x.span, e: E::IsNull(Box::new(a.clone()), false) }).reduce(|a, b| bin("or", a, b)).expect("it waits for one of them");
                        c.filter.into_iter().fold(none, |a, f| bin("and", a, f))
                    });
                    counts.push(leaf(Call { name: "count".into(), filter: any.reduce(|a, b| bin("or", a, b)), ..Call::default() }, &h, false)?);
                }
                match counts.len() {
                    0 => Err(Fault::new(x.span, "nothing in this number can wait").fix("`waiting(...)` needs a number that uses a link with `or wait`")),
                    1 => Ok(counts.remove(0)),
                    _ => Ok(format!("({})", counts.join(" + "))),
                }
            }
            E::Call(c) if c.name == "complete" => {
                let mut inner = vec![];
                self.number(&c.args[0], home, &mut inner)?;
                let mut none = vec![];
                for l in inner {
                    let e = self.entity(&l.home);
                    if l.call.args.iter().any(|a| self.waits(a, e)) {
                        let w = format!("{} = 0", leaf(l.call.clone(), &l.home, true)?);
                        if !none.contains(&w) {
                            none.push(w);
                        }
                    }
                }
                let v = self.number(&c.args[0], home, leaves)?;
                Ok(format!("CASE WHEN {} THEN {v} END", none.join(" AND ")))
            }
            E::Call(c) if c.gathers() => {
                let h = home.ok_or_else(|| Fault::new(x.span, "this number does not say whose rows it counts"))?;
                leaf((**c).clone(), h, false)
            }
            // a name after `by`
            E::Path(p) if p[0].is_empty() => Ok(format!("⦃{}⦄", p[1])),
            E::Num(n) => Ok(self.d.number(n)),
            E::Text(t) => Ok(self.d.text(t)),
            E::Date(d) => Ok(self.d.said_day(d)),
            E::Bool(b) => Ok(b.to_string()),
            E::Null => Ok("NULL".into()),
            E::Not(a) => Ok(format!("NOT ({})", self.number(a, home, leaves)?)),
            E::IsNull(a, not) => Ok(format!("({} IS {}NULL)", self.number(a, home, leaves)?, if *not { "NOT " } else { "" })),
            E::Like(a, b, not) => Ok(self.d.like(&self.number(a, home, leaves)?, *not, &self.number(b, home, leaves)?)),
            E::Between(a, b, c) => {
                let v = [self.number(a, home, leaves)?, self.number(b, home, leaves)?, self.number(c, home, leaves)?];
                Ok(self.between(v, [a, b, c].map(|x| self.number_type(x, home))))
            }
            E::In(a, l, not, _) => {
                let l = l.iter().map(|v| bare_number(v).map_or_else(|| self.number(v, home, leaves), Ok)).collect::<Result<Vec<_>>>()?;
                Ok(format!("({}{} IN ({}))", self.number(a, home, leaves)?, if *not { " NOT" } else { "" }, l.join(", ")))
            }
            E::Neg(a) => Ok(format!("-({})", self.number(a, home, leaves)?)),
            E::Bin(op, a, b) => {
                let (va, vb) = (self.number(a, home, leaves)?, self.number(b, home, leaves)?);
                let ty = [self.number_type(a, home), self.number_type(b, home)];
                Ok(match *op {
                    "/" => format!("({})", self.over(&va, &vb, b)),
                    "%" => self.d.rest(&va, &vb, ty),
                    // a sum has 38 digits already, a product of two of them needs them all
                    _ => self.d.days(op, &va, &vb, ty).unwrap_or_else(|| self.compared(op, va, vb, ty)),
                })
            }
            E::Else(a, b) => {
                let v = self.choices(&[a, b], home, leaves)?;
                Ok(format!("coalesce({}, {})", v[0], v[1]))
            }
            E::Case(w, o) => {
                let v = self.choices(&w.iter().map(|w| &w.1).chain(o.as_deref()).collect::<Vec<_>>(), home, leaves)?;
                let whens = w.iter().zip(&v).map(|((c, _), v)| Ok((self.number(c, home, leaves)?, self.may_be_empty(c), v.clone()))).collect::<Result<_>>()?;
                Ok(self.case(whens, v.get(w.len()).cloned()))
            }
            E::Call(c) => {
                let all: Vec<&X> = c.args.iter().collect();
                let a = if matches!(c.name.as_str(), "greatest" | "least") { self.choices(&all, home, leaves)? } else { all.iter().map(|a| self.number(a, home, leaves)).collect::<Result<Vec<_>>>()? };
                Ok(self.both_there(c, &a, self.calls(c, &a, &|i| c.args.get(i).map_or(Ty::Unknown, |a| self.number_type(a, home))), &|_| true))
            }
            _ => Err(Fault::new(x.span, "this is not an expression over numbers")),
        }
    }

    /// May there be no such number? A sum or a count over no rows is 0; the smallest of nothing, a ratio, the month before are missing.
    pub fn may_be_empty(&self, x: &X) -> bool {
        match &x.e {
            E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::IsNull(..) => false,
            E::Path(p) if p.len() == 1 && !p[0].is_empty() => self.p.measure(&p[0]).is_none_or(|m| self.may_be_empty(&m.expr)),
            E::Null | E::Path(_) | E::Bin("/" | "%", ..) => true,
            E::Else(a, b) => self.may_be_empty(a) && self.may_be_empty(b),
            E::Call(c) if matches!(c.name.as_str(), "waiting" | "rank") => false,
            E::Call(c) if c.gathers() && c.per.is_none() => !matches!(c.name.as_str(), "sum" | "count") || c.at_last.is_some(),
            E::Call(c) if matches!(c.name.as_str(), "round" | "floor" | "ceil" | "abs") => c.args.iter().any(|a| self.may_be_empty(a)),
            E::Call(_) => true,
            _ => x.parts().into_iter().any(|p| self.may_be_empty(p)),
        }
    }

    pub fn number_type(&self, x: &X, home: Option<&str>) -> Ty {
        self.types.borrow_mut().number(kept(x.clone()), home.and_then(|h| self.p.entity(h))).map_or(Ty::Unknown, |i| i.ty)
    }

    /// Values whose order matters. That of texts is the same in every database.
    pub fn in_order<const N: usize>(&self, v: [String; N], ty: [Ty; N]) -> [String; N] {
        if ty.contains(&Ty::Text) { v.map(|v| self.d.by_bytes(&v)) } else { v }
    }

    /// Two values with a sign between them; `<` goes by their order, `=` does not.
    pub fn compared(&self, op: &str, a: String, b: String, ty: [Ty; 2]) -> String {
        let [a, b] = if matches!(op, "<" | ">" | "<=" | ">=") { self.in_order([a, b], ty) } else { [a, b] };
        format!("({a} {op} {b})")
    }

    pub fn between(&self, v: [String; 3], ty: [Ty; 3]) -> String {
        let [a, low, high] = self.in_order(v, ty);
        format!("({a} BETWEEN {low} AND {high})")
    }

    /// What an aggregate takes: the smallest text is the smallest by its bytes. `ty`: the type of these values.
    fn taken_from(&self, name: &str, a: String, ty: Ty) -> String {
        if matches!(name, "min" | "max") { self.in_order([a], [ty]).concat() } else { a }
    }

    /// Numbers of which one is taken.
    fn choices(&self, all: &[&X], home: Option<&str>, leaves: &mut Vec<Leaf>) -> Result<Vec<String>> {
        let types: Vec<Ty> = all.iter().map(|x| self.number_type(x, home)).collect();
        let v = all.iter().map(|x| self.number(x, home, leaves)).collect::<Result<Vec<_>>>()?;
        Ok(self.agree(v, all, &types))
    }

}

struct Leaf {
    home: String,
    call: Call,
    /// count the rows that wait instead
    waits: bool,
    ty: Ty,
    /// nothing summed is 0, the smallest of nothing is missing
    zero: bool,
    id: String,
}

/// Which rows a question reads: needed to know what a changed row can change.
#[derive(Clone, Debug)]
pub struct Read {
    pub home: String,
    pub dims: Vec<X>,
    pub need: Vec<X>,
}

pub struct Asked {
    pub sql: String,
    pub dims: Vec<String>,
    pub numbers: Vec<String>,
    pub reads: Vec<Read>,
}

/// A number as it is written in the program, with its sign.
pub fn bare_number(x: &X) -> Option<String> {
    match &x.e {
        E::Num(n) => Some(n.clone()),
        E::Neg(a) => bare_number(a).map(|n| format!("-{n}")),
        _ => None,
    }
}

pub fn said(x: &X, n: usize) -> String {
    match &x.e {
        E::Path(p) => p.last().cloned().unwrap_or_default(),
        E::Call(c) => c.name.clone(),
        _ => format!("column{}", n + 1),
    }
}

pub fn paths_of(x: &X, out: &mut Vec<Vec<String>>) {
    if let E::Path(p) = &x.e {
        out.push(p.clone());
    }
    x.parts().into_iter().for_each(|p| paths_of(p, out));
}

/// Do these values of a source hang on its key alone?
pub fn in_key(rows: &Entity, by: &[X]) -> bool {
    let mut paths = vec![];
    by.iter().for_each(|x| paths_of(x, &mut paths));
    paths.iter().all(|p| p.len() == 1 && rows.key.contains(&p[0]))
}

/// The parts of `a and b and c`.
pub fn conjuncts(x: &X) -> Vec<&X> {
    match &x.e {
        E::Bin("and", a, b) => conjuncts(a).into_iter().chain(conjuncts(b)).collect(),
        _ => vec![x],
    }
}

/// A condition on the day itself, not on the things that have days.
pub fn speaks_of_day(x: &X, e: &Entity) -> bool {
    let mut paths = vec![];
    paths_of(x, &mut paths);
    paths.iter().any(|p| p == &["day"] || p.len() == 2 && p[0] == e.name && p[1] == "day")
}

fn columns_of(x: &X, out: &mut BTreeSet<String>) {
    if let E::Path(p) = &x.e
        && p.len() == 1
    {
        out.insert(p[0].clone());
    }
    x.parts().into_iter().for_each(|p| columns_of(p, out));
}
