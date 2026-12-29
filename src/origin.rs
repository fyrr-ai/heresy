//! Where every column comes from, and what the SQL does with it on the way. DuckDB's own parser takes the queries apart; this module only
//! follows the names in them, from the models down to the tables whose contents are made up.
use crate::engine::{Engine, Res};
use crate::project::{Project, Promise, Test};
use crate::sql::{Clock, Kind, Sql, text, unquote};
use crate::tree::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// A column of one of those tables: which table, and which of its columns.
pub type Col = (usize, usize);

/// The model's own table, as a later run of an incremental model finds it.
pub const OWN: usize = usize::MAX;

/// From here on: the tables that always contain the same, by the number of their node.
pub const FIXED: usize = usize::MAX / 2;

/// The node, if the column belongs to a table that always contains the same.
pub fn fixed(col: &Col) -> Option<usize> {
    (col.0 >= FIXED && col.0 != OWN).then(|| col.0 - FIXED)
}

/// What each row of a table adds to a number; or each pair of rows, if a column of one table is multiplied by a column of another.
#[derive(Clone, PartialEq)]
pub struct Share {
    pub tables: BTreeSet<usize>,
    pub sql: Tree,
    pub before: BTreeSet<usize>, // the tables that these rows were joined to
    pub after: BTreeSet<usize>,  // and those that were joined to them
    pub at: BTreeSet<usize>,     // the models that did so
    pub gone: bool,              // there may be none of these rows, as on the right side of a left join
}

/// How a number came about.
#[derive(Clone, Default)]
pub struct Sum {
    pub shares: Option<Vec<Share>>, // it is no more than what these are over all rows of their tables, if each row counts once
    pub loose: f64,                 // but for so much, because it was rounded or something was added
    pub added: bool,                // there is a sum or a count in it
    pub joined: bool, // other rows stood beside its own, or its own once more below them, so a row can be there several times
    many: bool,       // it is made of many rows
    pub wide: bool,   // and stands in more than one, as what a window adds up
}

/// The sums of a model, each with the name of its column.
type Named = Vec<(String, Sum)>;

/// An expression over those columns.
#[derive(Clone, Default)]
pub struct Term {
    pub sql: Vec<Tree>, // as the parser writes it, one for each part of a union; none if nobody can say it in a few words
    pub from: BTreeSet<Col>, // the columns that have a say in it
    pub copy: BTreeSet<Col>, // it is a copy of one of these, unless it is NULL or a constant
    pub sum: Sum,
    said: BTreeSet<usize>, // the notes about its parts
    gathered: bool,        // the SQL makes it out of many rows
    counts: bool,          // it says how many rows there are
    size: usize,
}

/// Something that the SQL does.
pub enum Note {
    Compared { left: Term, sign: &'static str, right: Term },
    Applied { whole: Term, inner: Term }, // a function or a cast, and what it is given
    // `group by`, `distinct`, `over (partition by … order by …)`, and the tables that have many rows for each: the SQL adds them up
    Keys(Vec<Term>, BTreeSet<usize>),
    Clause(Vec<Term>),          // what has to be true together, after `on` or `where`
    Branches(Term, Vec<usize>), // the number of the branch that is taken after `case`, `if` or `filter`, and where the conditions start
}

pub struct Noted {
    pub note: Note,
    pub test: bool, // in a test, which looks for the opposite of what somebody expects
}

#[derive(Clone)]
struct Field {
    name: String,
    term: Term,
    twice: bool, // the same as a column to the left of a `using`, so `*` leaves it out
}

/// What a query can read: its columns, or, if nobody knows them, all that they can come from.
#[derive(Clone, Default)]
struct Table {
    name: String,
    fields: Vec<Field>,
    open: Option<Term>,
    rows: Option<Rows>,
}

/// All rows of one of those tables are there, each of them once or more, but for those that have nothing in one of these columns.
#[derive(Clone)]
pub struct Rows {
    pub table: usize,
    pub filled: BTreeSet<usize>,
}

struct Scope<'a> {
    tables: Vec<Table>,
    made: Vec<Field>, // what the select list has named so far
    outer: Option<&'a Scope<'a>>,
}

type Ctes = HashMap<String, Rc<Table>>;

#[derive(Default)]
pub struct Origin {
    pub notes: Vec<Noted>,
    pub active: BTreeSet<usize>,             // the notes about something that can change the result
    pub busy: BTreeSet<Col>,                 // columns that decide something, or that something is computed from
    pub watched: BTreeSet<Col>,              // these, and those that only a test on the way to the model looks at
    pub tested: BTreeSet<Col>, // columns of which a test on the way asks more than that a value is there, or is one of a list
    pub passed: BTreeSet<Col>, // columns that are only copied into the result
    pub gathered: BTreeSet<Col>, // columns of which the result has a sum, the latest value or the like
    pub absent: BTreeSet<Col>, // columns of which a model wants the rows that have nothing there
    pub picked: Vec<(Col, Vec<String>)>, // columns of which it wants the rows that have one of these texts there
    pub spread: BTreeSet<Col>, // columns of which a model asks for many values at once
    pub amounts: BTreeSet<Col>, // those that it adds up
    pub limits: BTreeSet<Col>, // columns of which it asks for the least or the greatest value
    pub sorted: BTreeSet<Col>, // columns by which it puts rows in an order, to take the first of them or to number them
    pub counted: BTreeSet<Col>, // columns of which it counts the different values
    pub crossed: BTreeSet<usize>, // tables of which every row stands beside every row of others, or of which a value is meant to be the only one
    pub units: BTreeMap<Col, i64>, // columns in cents, seconds or the like, and how many of them it takes for one of what the model tells
    pub counts: BTreeSet<usize>,   // with so many rows the SQL does something that it does not do with fewer
    pub whole: usize,              // so many notes are about full refreshes
    pub later: HashMap<usize, Range<usize>>, // and these about what each version of the model does in a later run
    pub news: HashMap<String, u8>, // constants that only one of two versions has (0), or only one of them in a clause like this (1)
    pub aims: Vec<Tree>,           // what is true of the rows that a test of the model looks for
    pub parsed: HashMap<usize, String>, // the SQL of each model as the parser got it
    node: usize,                   // the model whose SQL is taken apart
    said: HashMap<usize, Range<usize>>, // the notes about each model
    tables: HashMap<String, Rc<Table>>,
    ranked: HashMap<usize, BTreeSet<usize>>, // notes about rows that a window only numbers, and the tables that they are from
    test: bool,
    turned: bool, // inside a `not`; the rows that a test looks for are the wrong ones
    quiet: bool,  // what is said here makes no column matter
}

/// With one row, these give what they are given.
const SAME: [&str; 27] = [
    "sum",
    "min",
    "max",
    "avg",
    "mean",
    "any_value",
    "arbitrary",
    "first",
    "last",
    "median",
    "quantile",
    "quantile_cont",
    "quantile_disc",
    "approx_quantile",
    "mode",
    "arg_min",
    "arg_max",
    "min_by",
    "max_by",
    "string_agg",
    "listagg",
    "group_concat",
    "bool_or",
    "bool_and",
    "first_value",
    "last_value",
    "nth_value",
];
const BESIDE: [&str; 2] = ["lag", "lead"];
const COUNT: [&str; 9] =
    ["count", "count_star", "count_if", "countif", "approx_count_distinct", "row_number", "rank", "dense_rank", "ntile"];
/// These count the rows that have something there, the others of them count all rows.
const COUNTED: [&str; 3] = ["count", "count_if", "countif"];
const GATHER: [&str; 2] = ["list", "array_agg"];
/// Is it in the list?
const HOLDS: [&str; 10] = [
    "list_contains",
    "list_has",
    "array_contains",
    "array_has",
    "list_has_any",
    "array_has_any",
    "list_has_all",
    "array_has_all",
    "&&",
    "@>",
];
/// What lies in the middle of all of them, or somewhere between.
const MIDDLE: [&str; 5] = ["median", "quantile", "quantile_cont", "quantile_disc", "approx_quantile"];
const SPREAD: [&str; 8] = ["stddev", "stddev_pop", "stddev_samp", "variance", "var_pop", "var_samp", "corr", "histogram"];
/// An expression with more parts than this is too long to be of use.
const LONG: usize = 400;

fn low(value: &Tree) -> String {
    value.as_str().unwrap_or_default().to_ascii_lowercase()
}

fn names(value: &Tree) -> Vec<String> {
    value.list().iter().map(low).collect()
}

/// What has to be true together.
fn conditions(e: &Tree) -> Vec<&Tree> {
    match e["type"].as_str() {
        Some("CONJUNCTION_AND") => e["children"].list().iter().flat_map(conditions).collect(),
        Some(_) => vec![e],
        None => vec![],
    }
}

fn is_expression(value: &Tree) -> bool {
    value["class"].as_str().is_some_and(|class| class != "TYPE")
}

/// Does it make one row out of many?
pub fn gathers(e: &Tree) -> bool {
    let name = low(&e["function_name"]);
    let own = e["class"] == "FUNCTION" && [&SAME[..], &COUNT, &GATHER, &SPREAD].iter().any(|all| all.contains(&name.as_str()));
    own || e.parts().any(|(key, part)| key != "subquery" && gathers(part))
}

/// The aggregates that take in every row and do not just pick one of them.
fn adds<'v>(e: &'v Tree, found: &mut Vec<&'v Tree>) {
    let name = low(&e["function_name"]);
    let all = ["sum", "avg", "mean", "string_agg", "listagg", "group_concat"];
    if [&all[..], &MIDDLE, &COUNTED, &GATHER, &SPREAD].iter().any(|all| all.contains(&name.as_str())) {
        found.push(e);
    }
    e.parts().filter(|(key, _)| *key != "subquery").for_each(|(_, part)| adds(part, found));
}

/// What an aggregate goes by when it picks one row out of many: `arg_max(name, day)`, `first(name order by day)`.
fn picks<'v>(e: &'v Tree, found: &mut Vec<Vec<&'v Tree>>) {
    let by: Vec<&Tree> = if ["arg_max", "arg_min", "max_by", "min_by"].contains(&low(&e["function_name"]).as_str()) {
        e["arguments"].list().iter().skip(1).take(1).map(|a| &a["expression"]).collect()
    } else {
        e["order_bys"]["orders"].list().iter().map(|o| &o["expression"]).collect()
    };
    if !by.is_empty() {
        found.push(by);
    }
    e.parts().filter(|(key, _)| *key != "subquery").for_each(|(_, part)| picks(part, found));
}

impl Term {
    fn known(sql: Tree) -> Term {
        Term { sql: vec![sql], size: 1, ..Term::default() }
    }

    /// Something that comes from all of these, in a way that nobody knows.
    fn mixed<'t>(terms: impl Iterator<Item = &'t Term>) -> Term {
        let mut all = Term::default();
        for term in terms {
            all.from.extend(&term.from);
            all.said.extend(&term.said);
            all.sum.with(&term.sum);
            all.gathered |= term.gathered;
            all.counts |= term.counts;
        }
        all
    }

    pub fn plain(&self) -> bool {
        self.sql.iter().all(|e| e["class"] == "COLUMN_REF") && !self.sql.is_empty()
    }

    /// The columns that it is made of, if the same values in them always give the same: it looks at no other rows.
    pub fn alone(&self) -> Option<&BTreeSet<Col>> {
        fn aside(e: &Tree) -> bool {
            let other = e["class"] == "COLUMN_REF" && columns_of(e).is_empty();
            other || ["WINDOW", "SUBQUERY"].iter().any(|c| e["class"] == *c) || e.parts().any(|(_, part)| aside(part))
        }
        (self.sql.len() == 1 && !self.gathered && !self.counts && !aside(&self.sql[0])).then_some(&self.from)
    }

    /// It says something about this column and about no other one, in its own row or in all rows that the model puts together.
    pub fn about(&self, column: &Col) -> bool {
        let own = |e: &Tree| Term { sql: vec![e.clone()], from: columns_of(e), ..Term::default() };
        !self.counts && self.from.contains(column) && self.sql.iter().map(own).all(|p| p.from.len() < 2 && p.alone().is_some())
    }

    /// Is there a `+` or a `-` in it?
    pub fn adds(&self) -> bool {
        fn find(e: &Tree) -> bool {
            let own = ["+", "-"].iter().any(|sign| e["function_name"] == *sign) && e["arguments"].list().len() == 2;
            own || e.parts().any(|(_, part)| find(part))
        }
        self.sql.iter().any(find)
    }

    /// The column that it is a copy of, or a cast of: it is there wherever the column is.
    pub fn cast(&self) -> Option<Col> {
        fn inner(e: &Tree) -> &Tree {
            if e["class"] == "CAST" && e["try_cast"] != true { inner(&e["child"]) } else { e }
        }
        let [sql] = &self.sql[..] else { return None };
        (inner(sql)["class"] == "COLUMN_REF").then(|| columns_of(sql).into_iter().next()).flatten()
    }

    /// Is it made of many rows, like the newest date of a table?
    /// Does it give the rows numbers in some order, as `row_number()` does?
    pub fn ranks(&self) -> bool {
        self.counts && !self.sum.added
    }

    pub fn gathered(&self) -> bool {
        self.gathered
    }

    /// It is nothing but the moment of the run, as in `current_timestamp as loaded_at`.
    pub fn ticks(&self) -> bool {
        self.from.is_empty() && !self.sql.is_empty() && self.sql.iter().all(|e| Clock::named(&e.to_string()))
    }

    /// It is the same in every world.
    pub fn settled(&self) -> bool {
        self.from.iter().all(|c| fixed(c).is_some())
    }
}

impl Sum {
    fn with(&mut self, other: &Sum) {
        self.loose += other.loose;
        self.added |= other.added;
        self.joined |= other.joined;
        self.many |= other.many;
        self.wide |= other.wide;
    }
}

impl Table {
    fn terms(&mut self) -> impl Iterator<Item = &mut Term> {
        self.fields.iter_mut().map(|f| &mut f.term).chain(&mut self.open)
    }

    fn all(&self) -> impl Iterator<Item = &Term> {
        self.fields.iter().map(|f| &f.term).chain(&self.open)
    }

    fn column(&self, name: &str) -> Option<&Term> {
        self.fields.iter().find(|f| f.name == name).map(|f| &f.term)
    }

    /// The table under another name, and its columns under other names.
    fn called(mut self, name: &str, columns: &[String]) -> Table {
        self.name = name.to_string();
        if let Some(open) = &self.open {
            self.fields.extend(columns.iter().skip(self.fields.len()).map(|c| Field {
                name: c.clone(),
                term: open.clone(),
                twice: false,
            }));
        }
        self.fields.iter_mut().zip(columns).for_each(|(f, c)| f.name.clone_from(c));
        self
    }
}

impl Scope<'_> {
    fn find(&self, path: &[String]) -> Option<Term> {
        // `alias.column`, or a column of which the rest of the path is a part
        let named = (1..path.len()).find_map(|i| {
            self.tables.iter().filter(|t| t.name == path[i - 1]).find_map(|t| t.column(&path[i])).map(|t| (t, &path[i + 1..]))
        });
        let bare = || {
            self.tables
                .iter()
                .find_map(|t| t.column(&path[0]))
                .or_else(|| self.made.iter().find(|f| f.name == path[0]).map(|f| &f.term))
        };
        if let Some((term, rest)) = named.or_else(|| bare().map(|t| (t, &path[1..]))) {
            let mut term = term.clone();
            if !rest.is_empty() {
                let within = |e: &Tree| {
                    let names = e["column_names"].list();
                    if !names.is_empty() {
                        return column(names.iter().cloned().chain(rest.iter().map(|r| r.as_str().into())).collect());
                    }
                    let name = |r: &String| constant("STRING", r);
                    rest.iter().fold(e.clone(), |e, r| operator("STRUCT_EXTRACT", [e, name(r)]))
                };
                term.copy.clear();
                term.sum.shares =
                    term.sum.shares.map(|all| all.into_iter().map(|s| Share { sql: within(&s.sql), ..s }).collect());
                term.sql = term.sql.iter().map(within).collect();
            }
            return Some(term);
        }
        let open = self
            .tables
            .iter()
            .filter(|t| path.len() == 1 || t.name == path[path.len() - 2])
            .filter_map(|t| t.open.as_ref())
            .collect::<Vec<_>>();
        if open.is_empty() { self.outer?.find(path) } else { Some(Term::mixed(open.into_iter())) }
    }
}

/// The values that the SQL itself has written there as a possible result, as in `case when amount > 100 then 'large' else 'small' end`.
pub fn written_in(e: &Tree) -> Vec<&str> {
    let name = low(&e["function_name"]);
    match e["class"].as_str() {
        Some("CONSTANT") => e["literal"]["text"].as_str().into_iter().collect(),
        Some("CAST") => written_in(&e["child"]),
        Some("CASE") => {
            let results = e["case_checks"].list().iter().map(|check| &check["then_expr"]);
            results.chain([&e["else_expr"]]).flat_map(written_in).collect()
        }
        Some("OPERATOR") if e["type"] == "OPERATOR_COALESCE" => e["children"].list().iter().flat_map(written_in).collect(),
        Some("FUNCTION") if ["if", "ifnull", "iff"].contains(&name.as_str()) => {
            let given = e["arguments"].list().iter().map(|a| &a["expression"]);
            given.skip(usize::from(name != "ifnull")).flat_map(written_in).collect()
        }
        _ => vec![],
    }
}

/// Does it say itself that there is nothing, as `case when … then null` does?
pub fn says_null(e: &Tree) -> bool {
    match e["class"].as_str() {
        Some("CONSTANT") => e["literal"]["kind"] == "NULL_LITERAL",
        Some("CAST") => says_null(&e["child"]),
        Some("CASE") => {
            // what stands after `else` may be there because nothing does
            let last = &e["else_expr"];
            e["case_checks"].list().iter().any(|check| says_null(&check["then_expr"]))
                || last["class"] != "CONSTANT" && says_null(last)
        }
        Some("FUNCTION") if ["if", "iff"].contains(&low(&e["function_name"]).as_str()) => {
            e["arguments"].list().iter().skip(1).any(|given| says_null(&given["expression"]))
        }
        _ => false,
    }
}

/// Two columns that an expression makes one of, so that two pairs can give the same: 1 and 11 side by side are the same text as 11 and 1, and
/// 1 * 100 + 101 is the same number as 2 * 100 + 1. And the number that it takes for that.
pub fn glued(e: &Tree) -> Vec<(Col, f64)> {
    fn given(e: &Tree) -> impl Iterator<Item = &Tree> {
        e["arguments"].list().iter().map(|a| &a["expression"])
    }
    fn parts(e: &Tree, all: &mut Vec<Option<Col>>) {
        if e["function_name"] == "||" || e["function_name"] == "concat" {
            given(e).for_each(|e| parts(e, all));
        } else {
            let columns = columns_of(e);
            all.push(columns.first().copied().filter(|_| columns.len() == 1));
        }
    }
    let mut all = vec![];
    parts(e, &mut all);
    let beside = all.windows(2).filter_map(|two| Some([two[0]?, two[1]?])).flatten().map(|c| (c, 11.0));
    let times = |e: &Tree| {
        let by = given(e).filter_map(|e| e["literal"]["text"].as_str()?.parse::<f64>().ok()).next();
        by.filter(|n| e["function_name"] == "*" && *n > 1.0)
    };
    let sum: Vec<&Tree> = given(e).filter(|_| e["function_name"] == "+").collect();
    let below = |i: usize| Some((columns_of(sum.get(1 - i)?).into_iter().next()?, times(sum[i])? + 1.0));
    beside.chain((0..2).filter_map(below)).collect()
}

/// How many are one, where something is divided by a hundred, or multiplied by 0.01.
fn parts_of_one(name: &str, given: &[Term]) -> Option<i64> {
    let number = |term: &Term| {
        let mut e = term.sql.first()?;
        while e["class"] == "CAST" {
            e = &e["child"];
        }
        e["literal"]["text"].as_str()?.parse::<f64>().ok()
    };
    let n = match (name, given) {
        ("/" | "//", [_, by]) => number(by)?,
        ("*", [a, b]) => 1.0 / number(a).or_else(|| number(b)).filter(|n| *n > 0.0)?,
        _ => return None,
    };
    (n > 9.5 && n < 1e16 && (n - n.round()).abs() < 1e-6).then_some(n.round() as i64)
}

/// The columns that an expression reads.
pub fn columns_of(e: &Tree) -> BTreeSet<Col> {
    fn look(e: &Tree, found: &mut BTreeSet<Col>) {
        match e["column_names"][0].as_str().and_then(|n| n.strip_prefix("_sin_")?.split_once('_')) {
            Some((t, c)) => found.extend(t.parse().ok().zip(c.parse().ok())),
            None => e.parts().for_each(|(_, part)| look(part, found)),
        }
    }
    let mut found = BTreeSet::new();
    look(e, &mut found);
    found
}

/// A column and the texts that it has to be one of, as in `status = 'paid'` and `status in ('paid', 'sent')`.
fn picked(e: &Tree) -> Option<(Col, Vec<String>)> {
    let sides = match e["type"].as_str()? {
        "COMPARE_EQUAL" => vec![&e["left"], &e["right"]],
        "COMPARE_IN" => e["children"].list().iter().collect(),
        _ => return None,
    };
    let (texts, others): (Vec<&Tree>, Vec<&Tree>) = sides.into_iter().partition(|e| e["literal"]["kind"] == "STRING");
    let column = others.first().filter(|e| others.len() == 1 && e["class"] == "COLUMN_REF")?;
    Some((
        columns_of(column).pop_first()?,
        texts.iter().filter_map(|e| Some(e["literal"]["text"].as_str()?.to_string())).collect(),
    ))
}

/// The name under which a table stands in the text that the parser gets.
fn stand_in(node: usize) -> String {
    format!("_sin_n{node}")
}

/// What a later run of a model gives.
fn next(node: usize) -> String {
    format!("_sin_next{node}")
}

/// The name of a column in an expression: nobody else has names like these.
pub fn column_name((table, column): Col) -> String {
    format!("_sin_{table}_{column}")
}

/// Takes queries apart. Nothing for one that the parser does not know.
fn parse(engine: &mut Engine, texts: &[String]) -> Res<Vec<Option<Tree>>> {
    if texts.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<String> = texts.iter().enumerate().map(|(i, t)| format!("({i}, {})", text(t))).collect();
    let rows = engine.ask(&format!("select json_serialize_sql(q, skip_null := true, skip_empty := true, skip_default := true) as q from (values {}) t(i, q) order by i", rows.join(", ")))?;
    let node = |mut row: Value| Some(row.pointer_mut("/q/statements/0/node")?.take()).filter(Value::is_object);
    Ok(rows.into_iter().map(|row| node(row).map(Tree::from)).collect())
}

/// Two models, each with those of the `views` that only this one needs, parents first.
pub fn sides(project: &Project, views: &[usize], roots: [usize; 2]) -> [Vec<usize>; 2] {
    let above = |root: usize| {
        let mut all: HashSet<usize> = [root].into();
        for v in views.iter().rev().filter(|v| **v != root) {
            if all.iter().any(|n| project.nodes[*n].parents.contains(v)) {
                all.insert(*v);
            }
        }
        all
    };
    let [a, b] = roots.map(above);
    let only = |own: &HashSet<usize>, other: &HashSet<usize>| {
        views.iter().copied().filter(|v| own.contains(v) && !other.contains(v)).collect()
    };
    [only(&a, &b), only(&b, &a)]
}

/// The constants that only one of two models has, or the models before it that the other one does not need: 0. And 1 for those that both have,
/// but one of them in a clause that the other one does not have.
pub fn news(project: &Project, views: &[(usize, &str)], roots: [usize; 2]) -> HashMap<String, u8> {
    let sides = sides(project, &views.iter().map(|v| v.0).collect::<Vec<_>>(), roots);
    let [a, b] = sides.map(|own| {
        let mut clauses: HashMap<Vec<String>, Vec<String>> = HashMap::new(); // each with its constants
        for sql in views.iter().filter(|v| own.contains(&v.0)).map(|v| Sql::new(v.1)) {
            let constant = |i: usize| match sql.kind(i) {
                Some(Kind::Text) => Some(unquote(sql.raw(i))),
                Some(Kind::Number) => Some(sql.raw(i).to_string()),
                _ => None,
            };
            clauses.extend(
                sql.clauses().into_iter().map(|(from, to)| (sql.tags(from, to), (from..to).filter_map(constant).collect())),
            );
        }
        clauses
    });
    let mut news = HashMap::new();
    for (own, other) in [(&a, &b), (&b, &a)] {
        let known: HashSet<&String> = other.values().flatten().collect();
        for constant in own.iter().filter(|(clause, _)| !other.contains_key(*clause)).flat_map(|(_, all)| all) {
            news.insert(constant.clone(), u8::from(known.contains(constant)));
        }
    }
    news
}

impl Origin {
    /// Follows the columns of the `inputs` and of the tables that `always` contain the same through the `views` and the tests. What reaches
    /// a root matters.
    #[allow(clippy::too_many_arguments)]
    pub fn trace(
        engine: &mut Engine,
        project: &Project,
        inputs: &[usize],
        always: &BTreeMap<usize, Vec<String>>,
        views: &[(usize, &str)],
        roots: &[usize],
        tests: &[(&Test, bool)],
        news: HashMap<String, u8>,
        clock: Clock,
    ) -> Res<Origin> {
        let known = inputs.iter().copied().chain(always.keys().copied()).chain(views.iter().map(|v| v.0));
        let nodes: Vec<usize> = known.filter(|n| !project.nodes[*n].tags.is_empty()).collect();
        let stands: Vec<(&[String], String)> = nodes.iter().map(|n| (project.nodes[*n].tags.as_slice(), stand_in(*n))).collect();
        let later = roots.iter().filter_map(|r| Some((*r, project.nodes[*r].again.as_ref()?.as_ref().ok()?))).collect::<Vec<_>>();
        let mut texts: Vec<String> = views.iter().map(|(_, sql)| Sql::new(sql).redirect(&stands)).collect();
        texts.extend(later.iter().map(|(model, again)| {
            let stands: Vec<(&[String], String)> = nodes
                .iter()
                .map(|n| (project.nodes[*n].tags.as_slice(), if n == model { "_sin_own".into() } else { stand_in(*n) }))
                .collect();
            Sql::new(&Sql::new(again.sql.trim().trim_end_matches(';')).stop_clock(clock.today)).redirect(&stands)
        }));
        texts.extend(tests.iter().map(|(t, _)| Sql::new(&Sql::new(&t.sql).stop_clock(clock.today)).redirect(&stands)));
        let mut trees = parse(engine, &texts)?.into_iter().zip(&texts);

        let mut origin = Origin { news, ..Origin::default() };
        for (t, input) in inputs.iter().enumerate() {
            let columns = project.nodes[*input].columns.as_deref().map_err(String::clone)?;
            let named =
                columns.iter().enumerate().map(|(c, column)| (project.nodes[*input].twin(c), column.name.to_ascii_lowercase()));
            origin.bottom(&stand_in(*input), t, named);
        }
        for (node, columns) in always {
            origin.bottom(&stand_in(*node), FIXED + node, columns.iter().cloned().enumerate());
        }
        for (view, _) in views {
            let (tree, sql) = trees.next().unwrap();
            origin.node = *view;
            origin.parsed.insert(*view, sql.clone());
            let from = origin.notes.len();
            let table = origin.whole(tree.as_ref(), sql);
            origin.said.insert(*view, from..origin.notes.len());
            if roots.contains(view) {
                table.fields.iter().map(|f| &f.term).chain(&table.open).for_each(|term| origin.given_out(term));
            }
            origin.tables.insert(stand_in(*view), Rc::new(table));
        }
        origin.whole = origin.notes.len();
        for (model, again) in &later {
            let (tree, sql) = trees.next().unwrap();
            origin.node = *model;
            let from = origin.notes.len();
            let own: Vec<String> = origin.tables[&stand_in(*model)].fields.iter().map(|f| f.name.clone()).collect();
            origin.bottom("_sin_own", OWN, own.into_iter().enumerate());
            let table = origin.whole(tree.as_ref(), sql);
            table.fields.iter().for_each(|f| origin.given_out(&f.term));
            origin.tables.insert(next(*model), Rc::new(table));
            origin.later.insert(*model, from..origin.notes.len());
            // the columns that tell dbt which rows to replace
            let key: Vec<Sql> = again.key.iter().map(|k| Sql::new(k)).collect();
            let key: Vec<String> = key
                .iter()
                .flat_map(|k| (0..k.tokens.len()).filter(|i| k.name(*i)).map(|i| k.low(i)).collect::<Vec<_>>())
                .collect();
            let key: Vec<Term> = key.iter().filter_map(|c| origin.column(*model, c).cloned()).collect();
            origin.keys(key, BTreeSet::new());
        }
        for (test, asked) in tests {
            let (tree, sql) = trees.next().unwrap();
            (origin.test, origin.turned, origin.quiet) = (true, true, !asked);
            let (watched, from) = (std::mem::take(&mut origin.watched), origin.notes.len());
            let table = origin.whole(tree.as_ref(), sql);
            table.fields.iter().for_each(|f| origin.matters(&f.term));
            if *asked && test.error {
                let clauses =
                    origin.notes[from..].iter().filter_map(|n| if let Note::Clause(all) = &n.note { Some(all) } else { None });
                let clauses: Vec<&Vec<Term>> = clauses.collect();
                let all: Vec<Term> = clauses.iter().copied().flatten().cloned().collect();
                let aims: Vec<Tree> = together(&all).into_iter().chain(clauses.into_iter().flat_map(|c| together(c))).collect();
                origin.aims.extend(aims);
            }
            // every value that is made up passes such a test
            if !matches!(test.promise, Some(Promise::NotNull { .. } | Promise::Accepted { .. }))
                || !test.node.is_some_and(|n| inputs.contains(&n))
            {
                origin.tested.extend(&origin.watched);
            }
            origin.watched.extend(watched);
        }
        Ok(origin)
    }

    /// How new are the constants in it to one of two versions? As in `news`, and 2 if there is nothing new.
    pub fn rank(&self, e: &Tree) -> u8 {
        if e["class"] == "CONSTANT" {
            return e["literal"]["text"].as_str().and_then(|t| self.news.get(t)).copied().unwrap_or(2);
        }
        e.parts().map(|(_, part)| self.rank(part)).min().unwrap_or(2)
    }

    /// What a column of a node in the lab is.
    pub fn column(&self, node: usize, name: &str) -> Option<&Term> {
        self.tables.get(&stand_in(node))?.column(name)
    }

    /// Does a column of an incremental model say when the run was, and nothing else? It has to do so in the first run and in later ones.
    pub fn stamp(&self, model: usize, name: &str) -> bool {
        let later = self.tables.get(&next(model)).and_then(|table| table.column(name));
        self.column(model, name).is_some_and(Term::ticks) && later.is_none_or(Term::ticks)
    }

    /// The same for a column of the table that the last run has left.
    pub fn stamped(&self, model: usize, column: usize) -> bool {
        self.field(model, column).is_some_and(|field| self.stamp(model, &field.name))
    }

    /// The columns whose values a column of a model takes as they are.
    pub fn copies(&self, model: usize, column: usize) -> impl Iterator<Item = &Col> {
        self.field(model, column).into_iter().flat_map(|field| &field.term.copy)
    }

    fn field(&self, model: usize, column: usize) -> Option<&Field> {
        self.tables.get(&stand_in(model))?.fields.get(column)
    }

    /// Does a later run look at this column of its own table?
    pub fn reread(&self, column: usize) -> bool {
        [&self.busy, &self.gathered].iter().any(|columns| columns.contains(&(OWN, column)))
    }

    pub fn rows(&self, node: usize) -> Option<&Rows> {
        self.tables.get(&stand_in(node))?.rows.as_ref()
    }

    /// Which columns of a model were added up after a join: those of which it is known what they are made of, and the others.
    pub fn sums(&self, node: usize, columns: &[String]) -> (Named, Vec<String>) {
        let Some(table) = self.tables.get(&stand_in(node)) else { return Default::default() };
        let sum = |name: &String| Some((name.clone(), table.column(name).or(table.open.as_ref())?.sum.clone()));
        let sums = columns.iter().filter_map(sum).filter(|(_, sum)| sum.added && sum.joined);
        let (known, others): (Named, Named) =
            sums.filter(|(_, sum)| sum.shares.as_ref().is_none_or(|s| !s.is_empty())).partition(|s| s.1.shares.is_some());
        (known, others.into_iter().map(|s| s.0).collect())
    }

    /// Does a model add up anything after a join, and is it known what?
    pub fn adds_up(&self, node: usize) -> Option<bool> {
        let sums = self.tables.get(&stand_in(node))?.all().map(|t| &t.sum).filter(|sum| sum.added && sum.joined);
        sums.filter_map(|sum| sum.shares.as_ref().map_or(Some(false), |s| (!s.is_empty()).then_some(true))).max()
    }

    pub fn active(&self) -> impl Iterator<Item = &Noted> {
        self.active.iter().map(|i| &self.notes[*i])
    }

    /// Expressions that say which branch is taken.
    pub fn branches(&self) -> impl Iterator<Item = &Tree> {
        self.active().filter_map(|n| if let Note::Branches(way, _) = &n.note { Some(&way.sql) } else { None }).flatten()
    }

    /// The same for the SQL of one model, and where its conditions start.
    pub fn branches_of(&self, node: usize) -> impl Iterator<Item = (&Vec<Tree>, &Vec<usize>)> {
        let own = self.said.get(&node).cloned().unwrap_or_default().filter(|i| self.active.contains(i));
        own.filter_map(|i| match &self.notes[i].note {
            Note::Branches(way, places) => Some((&way.sql, places)),
            _ => None,
        })
    }

    /// Expressions that are true where two models say something different about a row: in a column of the result, or in a condition.
    pub fn differences(&self, sides: &[Vec<usize>; 2], roots: [usize; 2]) -> Vec<Tree> {
        let [one, other] = roots.map(|r| &self.tables[&stand_in(r)]);
        let results = one.fields.iter().filter_map(|f| Some((f.term.sql.clone(), other.column(&f.name)?.sql.clone())));
        let clauses = |side: &Vec<usize>| -> Vec<Vec<Tree>> {
            let notes = side.iter().filter_map(|v| self.said.get(v)).flat_map(|r| &self.notes[r.clone()]);
            let said = |n: &Noted| match &n.note {
                Note::Clause(all) => Some(together(all)),
                Note::Branches(way, _) => Some(way.sql.clone()),
                _ => None,
            };
            notes.filter_map(said).collect()
        };
        let [a, b] = [&sides[0], &sides[1]].map(clauses);
        let conditions = a.iter().cloned().zip(b.iter().cloned()).filter(|_| a.len() == b.len());
        let apart = |(a, b): (Vec<Tree>, Vec<Tree>)| {
            let ways = if a.is_empty() || b.is_empty() { 0 } else { a.len().max(b.len()) };
            (0..ways).map(|i| (a[i % a.len()].clone(), b[i % b.len()].clone())).filter(|(a, b)| a != b).collect::<Vec<_>>()
        };
        let sql = |(a, b)| Tree::node("COMPARISON", "COMPARE_DISTINCT_FROM", [("left", a), ("right", b)]);
        results.chain(conditions).flat_map(apart).map(sql).collect()
    }

    fn bottom(&mut self, name: &str, table: usize, columns: impl Iterator<Item = (usize, String)>) {
        let field = |(c, name): (usize, String)| {
            let sql = column([column_name((table, c)).as_str().into()].into_iter().collect());
            let sum = Sum {
                shares: (table < FIXED).then(|| {
                    vec![Share {
                        tables: [table].into(),
                        sql: sql.clone(),
                        before: BTreeSet::new(),
                        after: BTreeSet::new(),
                        at: BTreeSet::new(),
                        gone: false,
                    }]
                }),
                ..Sum::default()
            };
            Field {
                name,
                term: Term { from: [(table, c)].into(), copy: [(table, c)].into(), sum, ..Term::known(sql) },
                twice: false,
            }
        };
        self.tables.insert(
            name.to_string(),
            Rc::new(Table {
                name: name.to_string(),
                fields: columns.map(field).collect(),
                open: None,
                rows: (table < FIXED).then(|| Rows { table, filled: BTreeSet::new() }),
            }),
        );
    }

    /// The result of a whole query. If the parser does not know it, every column that it mentions matters, and can be anywhere in the result.
    fn whole(&mut self, tree: Option<&Tree>, sql: &str) -> Table {
        match tree {
            Some(tree) => self.query(tree, &Ctes::new(), None),
            None => {
                let sql = Sql::new(sql);
                let words: BTreeSet<String> = (0..sql.tokens.len()).filter(|i| sql.name(*i)).map(|i| sql.low(i)).collect();
                let read = self.tables.iter().filter(|(name, _)| words.contains(*name));
                let open =
                    Term::mixed(read.flat_map(|(_, t)| t.fields.iter()).filter(|f| words.contains(&f.name)).map(|f| &f.term));
                self.matters(&open);
                Table { open: Some(open), ..Table::default() }
            }
        }
    }

    fn note(&mut self, note: Note) -> usize {
        self.notes.push(Noted { note, test: self.test });
        self.notes.len() - 1
    }

    /// Whether a row is there, or what it says, depends on this.
    fn matters(&mut self, term: &Term) {
        self.active.extend(&term.said);
        let columns = term.from.iter().filter(|c| c.0 < FIXED);
        self.watched.extend(columns.clone());
        if !self.quiet {
            self.busy.extend(columns);
        }
    }

    fn given_out(&mut self, term: &Term) {
        if term.plain() {
            let list = if term.gathered { &mut self.gathered } else { &mut self.passed };
            list.extend(term.from.iter().filter(|c| c.0 < FIXED));
            self.active.extend(&term.said);
            // what a `filter` asks for decides which rows are added up
            let asked = term
                .said
                .iter()
                .filter_map(|i| if let Note::Branches(way, _) = &self.notes[*i].note { Some(&way.from) } else { None });
            let asked: BTreeSet<Col> = asked.flatten().filter(|c| c.0 < FIXED).copied().collect();
            self.watched.extend(&asked);
            self.busy.extend(asked);
        } else {
            self.matters(term);
        }
    }

    fn sort(&mut self, by: &[Term]) {
        self.sorted.extend(by.iter().filter(|_| !self.test).flat_map(|t| &t.copy));
    }

    fn keys(&mut self, terms: Vec<Term>, often: BTreeSet<usize>) {
        if !terms.is_empty() {
            terms.iter().for_each(|t| self.matters(t));
            let id = self.note(Note::Keys(terms, often));
            self.active.insert(id);
        }
    }

    /// The tables that have many rows for each group. Where rows of several tables stand side by side, there are many of those that are
    /// added up: orders by customer, and not customers.
    fn crowded(&mut self, e: &Tree, ctes: &Ctes, scope: &Scope) -> BTreeSet<usize> {
        let tables = |terms: &[Term]| terms.iter().flat_map(|t| &t.from).map(|c| c.0).collect::<BTreeSet<usize>>();
        let all = tables(
            &scope.tables.iter().flat_map(|t| t.fields.iter().map(|f| f.term.clone()).chain(t.open.clone())).collect::<Vec<_>>(),
        );
        if all.len() < 2 {
            return if gathers(e) { all } else { BTreeSet::new() };
        }
        let mut found = vec![];
        adds(e, &mut found);
        let mut crowds = BTreeSet::new();
        for term in found.into_iter().filter_map(|one| one["arguments"].list().first()) {
            let term = self.term(&term["expression"], ctes, scope);
            // each half of a `union all` has many rows of its own
            let halves: Vec<BTreeSet<usize>> = term.sql.iter().map(|way| columns_of(way).iter().map(|c| c.0).collect()).collect();
            let from = tables(&[term]);
            if from.len() == 1 || !halves.is_empty() && halves.iter().all(|half| half.len() == 1) {
                crowds.extend(from);
            }
        }
        crowds
    }

    fn query(&mut self, q: &Tree, ctes: &Ctes, outer: Option<&Scope>) -> Table {
        let mut ctes = ctes.clone();
        for cte in q["cte_map"]["map"].list() {
            let name = low(&cte["key"]);
            let table = self.query(&cte["value"]["query_node"], &ctes, outer).called(&name, &names(&cte["value"]["aliases"]));
            ctes.insert(name, Rc::new(table));
        }
        match q["type"].as_str().unwrap_or_default() {
            "SELECT_NODE" => self.select(q, &ctes, outer),
            "RECURSIVE_CTE_NODE" => {
                let first = self.query(&q["left"], &ctes, outer);
                ctes.insert(low(&q["cte_name"]), Rc::new(first.clone()));
                let next = self.query(&q["right"], &ctes, outer);
                let mut all = both(first, &next, false);
                all.terms().for_each(|t| t.sum.shares = None);
                all
            }
            "SET_OPERATION_NODE" => {
                let mut parts: Vec<Table> = q["children"].list().iter().map(|c| self.query(c, &ctes, outer)).collect();
                let by_name = q["setop_type"] == "UNION_BY_NAME";
                let mut all = if parts.is_empty() { Table::default() } else { parts.remove(0) };
                for part in &parts {
                    if q["setop_type"] != "UNION" && !by_name {
                        for (a, b) in all.fields.clone().iter().zip(&part.fields) {
                            let id = self.compare(&a.term, "=", &b.term);
                            self.active.extend(id);
                        }
                    }
                    all = both(all, part, by_name);
                }
                if q["setop_all"] != true || q["setop_type"] != "UNION" && !by_name {
                    self.keys(all.fields.iter().map(|f| f.term.clone()).collect(), BTreeSet::new());
                }
                all
            }
            _ => Table { open: Some(Term::default()), ..Table::default() },
        }
    }

    fn select(&mut self, q: &Tree, ctes: &Ctes, outer: Option<&Scope>) -> Table {
        let mut scope = Scope { tables: vec![], made: vec![], outer };
        self.from(&q["from_table"], ctes, &mut scope);
        beside(&mut scope.tables, self.node);
        let mut fields: Vec<Field> = vec![];
        let mut alone: Vec<Term> = vec![]; // what `group by all` groups by
        for item in q["select_list"].list() {
            if item["class"] == "STAR" {
                let all = self.star(item, ctes, &scope);
                alone.extend(all.iter().map(|f| f.term.clone()));
                fields.extend(all);
                continue;
            }
            let term = self.term(item, ctes, &scope);
            if !gathers(item) {
                alone.push(term.clone());
            }
            let name = if item["alias"].as_str().is_some() {
                low(&item["alias"])
            } else {
                names(&item["column_names"]).pop().unwrap_or_default()
            };
            let field = Field { name, term, twice: false };
            scope.made.push(field.clone());
            fields.push(field);
        }
        self.clause(&q["where_clause"], ctes, &scope);
        // as with `rollup`: the total of all is a row as well
        let again = q["group_sets"].list().len() > 1;
        fields.iter_mut().filter(|f| again && f.term.sum.many).for_each(|f| f.term.sum.wide = true);
        let groups = q["group_expressions"].list().iter().map(|g| {
            match g["literal"]["text"].as_str().and_then(|n| n.parse::<usize>().ok()) {
                Some(n) if g["class"] == "CONSTANT" => fields.get(n.wrapping_sub(1)).map(|f| f.term.clone()).unwrap_or_default(),
                _ => self.term(g, ctes, &scope),
            }
        });
        let groups: Vec<Term> = if q["aggregate_handling"] == "FORCE_AGGREGATES" { alone } else { groups.collect() };
        let rows = self.kept(q, &scope).filter(|_| groups.is_empty());
        let mut picked = vec![];
        [&q["select_list"], &q["having"], &q["qualify"]].into_iter().for_each(|e| picks(e, &mut picked));
        for by in picked {
            let by: Vec<Term> = by.into_iter().map(|e| self.term(e, ctes, &scope)).collect();
            self.sort(&by);
            let id = self.note(Note::Keys([groups.as_slice(), &by].concat(), BTreeSet::new()));
            self.active.insert(id);
        }
        if self.test && q["having"].is_null() {
            // `accepted_values` groups the rows as well, but it does not ask for a key
            groups.iter().for_each(|t| self.matters(t));
        } else {
            // a test that counts the rows of a group may only want to know whether there is one
            let many = if !self.test || several(&q["having"]) { &q["select_list"] } else { &Tree::Nothing };
            let often = self.crowded(many, ctes, &scope);
            self.keys(groups, often);
        }
        self.clause(&q["having"], ctes, &scope);
        self.clause(&q["qualify"], ctes, &scope);
        let modifiers = q["modifiers"].list();
        let cut = modifiers.iter().any(|m| m["type"] != "ORDER_MODIFIER");
        for m in modifiers {
            match m["type"].as_str().unwrap_or_default() {
                "DISTINCT_MODIFIER" => {
                    let on: Vec<Term> = m["distinct_on_targets"].list().iter().map(|e| self.term(e, ctes, &scope)).collect();
                    self.keys(if on.is_empty() { fields.iter().map(|f| f.term.clone()).collect() } else { on }, BTreeSet::new());
                }
                // the order matters if only some of the rows are kept
                "ORDER_MODIFIER" if cut => m["orders"].list().iter().for_each(|o| {
                    let term = self.term(&o["expression"], ctes, &scope);
                    self.sort(std::slice::from_ref(&term));
                    self.matters(&term);
                }),
                "LIMIT_MODIFIER" => {
                    let [most, first] = ["limit", "offset"].map(|key| whole_number(&m[key]).unwrap_or(0));
                    self.counts.extend([most, first, most + first]);
                }
                _ => {}
            }
        }
        // a list that becomes rows repeats what stands beside it
        let lists: Vec<Term> =
            q["select_list"].list().iter().filter(|e| calls(e, "unnest")).map(|e| self.term(e, ctes, &scope)).collect();
        if !lists.is_empty() {
            lists.iter().for_each(|t| self.matters(t));
            for sum in fields.iter_mut().map(|f| &mut f.term.sum) {
                sum.joined = true;
                sum.shares.iter_mut().flatten().for_each(|s| s.at.extend([self.node]));
            }
        }
        // DuckDB calls the second `id` of a result `id_1`
        for i in 0..fields.len() {
            let name = fields[i].name.clone();
            let before = fields[..i].iter().filter(|f| f.name == name).count();
            if before > 0 && !name.is_empty() {
                fields[i].name = format!("{name}_{before}");
            }
        }
        let open: Vec<&Term> = if q["select_list"].list().iter().any(|i| i["class"] == "STAR") {
            scope.tables.iter().filter_map(|t| t.open.as_ref()).collect()
        } else {
            vec![]
        };
        let open = (!open.is_empty()).then(|| Term::mixed(open.into_iter()));
        Table { name: String::new(), fields, open, rows }
    }

    /// Whose rows does this query keep? It may call the columns something else, add some, and look for partners of the rows.
    fn kept(&self, q: &Tree, scope: &Scope) -> Option<Rows> {
        let mut from = &q["from_table"];
        while from["type"] == "JOIN" && ["LEFT", "FULL"].iter().any(|how| from["join_type"] == *how) {
            from = &from["left"];
        }
        let parts = [&q["having"], &q["qualify"], &q["sample"], &from["sample"]];
        let whole = ["BASE_TABLE", "SUBQUERY"].iter().any(|kind| from["type"] == *kind)
            && parts.iter().all(|p| p.is_null())
            && q["group_sets"].list().is_empty()
            && q["modifiers"].list().iter().all(|m| m["type"] == "ORDER_MODIFIER")
            && !["unnest", "unlist", "generate_subscripts"].iter().any(|f| calls(&q["select_list"], f));
        // beside a column that no function is given, DuckDB does not take an aggregate that makes one row of all of them
        fn bare(e: &Tree, scope: &Scope) -> bool {
            let there = |name: &String| scope.tables.iter().any(|t| t.column(name).is_some());
            match e["class"].as_str() {
                Some("STAR") => true,
                Some("COLUMN_REF") => names(&e["column_names"]).last().is_some_and(there),
                Some("FUNCTION" | "WINDOW" | "SUBQUERY" | "LAMBDA") => false,
                _ => e.parts().any(|(_, part)| bare(part, scope)),
            }
        }
        let mut rows = scope.tables.first()?.rows.clone().filter(|_| whole && bare(&q["select_list"], scope))?;
        for e in conditions(&q["where_clause"]) {
            let named = (e["type"] == "OPERATOR_IS_NOT_NULL").then(|| names(&e["children"][0]["column_names"]));
            let (t, c) = scope.find(&named.filter(|n| !n.is_empty())?)?.cast()?;
            (t == rows.table).then(|| rows.filled.insert(c))?;
        }
        Some(rows)
    }

    fn star(&mut self, e: &Tree, ctes: &Ctes, scope: &Scope) -> Vec<Field> {
        let of = low(&e["relation_name"]);
        let gone =
            [names(&e["exclude_list"]), e["qualified_exclude_list"].list().iter().map(|c| low(&c["column"])).collect()].concat();
        let mut found: Vec<Field> = vec![];
        for table in scope.tables.iter().filter(|t| of.is_empty() || t.name == of) {
            found.extend(table.fields.iter().filter(|f| !(gone.contains(&f.name) || f.twice && of.is_empty())).cloned());
        }
        for new in e["replace_list"].list() {
            let term = self.term(&new["value"], ctes, scope);
            found.iter_mut().filter(|f| f.name == low(&new["key"])).for_each(|f| f.term = term.clone());
        }
        for new in e["rename_list"].list() {
            let old = names(&new["key"]).pop().unwrap_or_else(|| {
                low(if new["key"]["column"].as_str().is_some() { &new["key"]["column"] } else { &new["key"] })
            });
            found.iter_mut().filter(|f| f.name == old).for_each(|f| f.name = low(&new["value"]));
        }
        found
    }

    fn from(&mut self, t: &Tree, ctes: &Ctes, scope: &mut Scope) {
        let (alias, columns) = (low(&t["alias"]), names(&t["column_name_alias"]));
        let table = match t["type"].as_str().unwrap_or_default() {
            "EMPTY" | "" => return,
            "JOIN" => {
                let first = scope.tables.len();
                self.from(&t["left"], ctes, scope);
                let second = scope.tables.len();
                self.from(&t["right"], ctes, scope);
                let (left, right) = scope.tables.split_at_mut(second);
                let how = |sides: [&str; 2]| sides.contains(&t["join_type"].as_str().unwrap_or_default());
                // every row of one meets every row of the other
                let mut asked = names(&t["using_columns"]);
                column_names(&t["condition"], &mut asked);
                if asked.is_empty() && ["CROSS", "REGULAR"].iter().any(|kind| t["ref_type"] == *kind) {
                    for (side, tables) in [("left", &left[first..]), ("right", &*right)] {
                        let plain = t[side]["type"] == "BASE_TABLE" || t[side]["type"] == "SUBQUERY";
                        self.crossed.extend(only(tables).filter(|_| plain && !self.test));
                    }
                }
                let missing = left[first..]
                    .iter_mut()
                    .filter(|_| how(["RIGHT", "FULL"]))
                    .chain(right.iter_mut().filter(|_| how(["LEFT", "FULL"])));
                missing.flat_map(Table::terms).flat_map(|t| t.sum.shares.iter_mut().flatten()).for_each(|s| s.gone = true);
                let mut using = names(&t["using_columns"]);
                if t["ref_type"] == "NATURAL" {
                    let left: Vec<&String> =
                        scope.tables[first..second].iter().flat_map(|t| &t.fields).map(|f| &f.name).collect();
                    using = scope.tables[second..]
                        .iter()
                        .flat_map(|t| &t.fields)
                        .map(|f| f.name.clone())
                        .filter(|n| left.contains(&n))
                        .collect();
                }
                let mut same = vec![];
                for name in using {
                    let side = |tables: &[Table]| tables.iter().find_map(|t| t.column(&name).cloned());
                    let Some((a, b)) = side(&scope.tables[first..second]).zip(side(&scope.tables[second..])) else { continue };
                    [&a, &b].into_iter().for_each(|t| self.matters(t));
                    let id = self.compare(&a, "=", &b);
                    self.active.extend(&id);
                    let [left, right] = [&a, &b].map(|t| t.sql.first().cloned().unwrap_or(Tree::Nothing));
                    let sql = Tree::node("COMPARISON", "COMPARE_EQUAL", [("left", left), ("right", right)]);
                    same.push(Term {
                        from: a.from.union(&b.from).copied().collect(),
                        said: id.into_iter().collect(),
                        ..Term::known(sql)
                    });
                    scope.tables[second..]
                        .iter_mut()
                        .flat_map(|t| &mut t.fields)
                        .filter(|f| f.name == name)
                        .for_each(|f| f.twice = true);
                }
                if !same.is_empty() {
                    let id = self.note(Note::Clause(same));
                    self.active.insert(id);
                }
                // `asof` takes the newest one of several rows, and there had better be no two of them
                if t["ref_type"] == "ASOF" {
                    let mut sides = vec![];
                    sides_of(&t["condition"], &mut sides);
                    let right = scope.tables[second..].iter().flat_map(|t| t.fields.iter().map(|f| &f.term).chain(&t.open));
                    let right: BTreeSet<Col> = right.flat_map(|t| t.from.iter().copied()).collect();
                    let own = |t: &Term| !t.from.is_empty() && t.from.is_subset(&right);
                    let key: Vec<Term> = sides.into_iter().map(|e| self.term(e, ctes, scope)).filter(own).collect();
                    self.sort(&key);
                    self.keys(key, BTreeSet::new());
                }
                return self.clause(&t["condition"], ctes, scope);
            }
            "BASE_TABLE" => {
                let path = names(&t["qualified_name"]["path"]);
                let name = path.last().cloned().unwrap_or_default();
                let known = ctes.get(&name).filter(|_| path.len() == 1).or_else(|| self.tables.get(&name));
                let table = known.map_or_else(|| Table { open: Some(Term::default()), ..Table::default() }, |t| Table::clone(t));
                table.called(if alias.is_empty() { &name } else { &alias }, &columns)
            }
            "SUBQUERY" => self.query(&t["subquery"]["node"], ctes, Some(scope)).called(&alias, &columns),
            "EXPRESSION_LIST" => {
                // each row is a part of its own, as in a union
                let mut rows: Vec<&Tree> = t["values"].list().iter().collect();
                rows.sort_by_key(|row| self.rank(row));
                let mut rows = rows.into_iter().take(8).map(|row| {
                    let field =
                        |(i, e): (usize, &Tree)| Field { name: format!("col{i}"), term: self.term(e, ctes, scope), twice: false };
                    Table { fields: row.list().iter().enumerate().map(field).collect(), ..Table::default() }
                });
                let first = rows.next().unwrap_or_default();
                rows.fold(first, |all, row| both(all, &row, false)).called(&alias, &columns)
            }
            "TABLE_FUNCTION" => {
                let mut term = self.term(&t["function"], ctes, scope);
                self.matters(&term);
                let function = low(&t["function"]["function_name"]);
                let name = if alias.is_empty() { function.clone() } else { alias };
                if ["unnest", "generate_series", "range"].contains(&function.as_str()) {
                    if function != "unnest" {
                        term.sql = ["1", "-1"].iter().flat_map(|at| term.sql.iter().map(|all| element(all, at))).collect();
                    }
                    // the only column has the name of the function, and whoever gives the table a name may mean the column
                    let field = |name: &str, twice: bool| Field { name: name.to_string(), term: term.clone(), twice };
                    let fields = vec![field(&function, false), field(&name, true)];
                    Table { fields, ..Table::default() }.called(&name, &columns)
                } else if ["json_each", "json_tree"].contains(&function.as_str()) {
                    let given = &t["function"]["arguments"][0]["expression"];
                    let given = self.term(given, ctes, scope).sql;
                    let all = constant("STRING", "$.*");
                    let made = |how: &dyn Fn(&Tree) -> Tree| Term {
                        sql: given.iter().map(|e| element(&how(e), "1")).collect(),
                        copy: BTreeSet::new(),
                        ..term.clone()
                    };
                    let field = |name: &str, term: Term| Field { name: name.to_string(), term, twice: false };
                    let fields = vec![
                        field("key", made(&|e| call("json_keys", &[e]))),
                        field("value", made(&|e| call("json_extract", &[e, &all]))),
                    ];
                    Table { fields, open: Some(Term::mixed([&term].into_iter())), ..Table::default() }.called(&name, &[])
                } else {
                    Table { open: Some(Term::mixed([&term].into_iter())), ..Table::default() }.called(&name, &columns)
                }
            }
            // `pivot` and its like: everything in it matters, and can be anywhere in what comes out
            _ => {
                let mut inside = Scope { tables: vec![], made: vec![], outer: Some(scope) };
                self.from(&t["source"], ctes, &mut inside);
                let all: Vec<&Term> =
                    inside.tables.iter().flat_map(|t| t.fields.iter().map(|f| &f.term).chain(&t.open)).collect();
                all.iter().for_each(|t| self.matters(t));
                let mut open = Term::mixed(all.into_iter());
                open.sum.added |= calls(&t["aggregates"], "sum");
                let kept = names(&t["groups"]).into_iter().filter_map(|name| {
                    let term = inside.find(std::slice::from_ref(&name))?;
                    Some(Field { name, term, twice: false })
                });
                Table { fields: kept.collect(), open: Some(open), ..Table::default() }.called(&alias, &columns)
            }
        };
        scope.tables.push(table);
    }

    /// What has to be true of a row, after `on`, `where`, `having` or `qualify`.
    fn clause(&mut self, e: &Tree, ctes: &Ctes, scope: &Scope) {
        let terms: Vec<Term> = conditions(e).into_iter().map(|e| self.term(e, ctes, scope)).collect();
        if !self.test {
            let none = terms
                .iter()
                .flat_map(|t| &t.sql)
                .filter(|e| e["type"] == "OPERATOR_IS_NULL" && e["children"][0]["class"] == "COLUMN_REF");
            self.absent.extend(none.flat_map(columns_of));
            self.picked.extend(terms.iter().flat_map(|t| &t.sql).filter_map(picked));
        }
        if !terms.is_empty() {
            terms.iter().for_each(|t| self.matters(t));
            let id = self.note(Note::Clause(terms));
            self.active.insert(id);
        }
    }

    fn compare(&mut self, left: &Term, sign: &'static str, right: &Term) -> Option<usize> {
        for (one, other) in [(left, right), (right, left)] {
            for n in other.sql.iter().filter(|_| one.counts).filter_map(whole_number) {
                self.counts.insert(n);
                // `row_number() … = 1` is there in case that there are several, and `<= 5` counts on it
                let holds = |k: usize| if std::ptr::eq(one, left) { true_of(k, sign, n) } else { true_of(n, sign, k) };
                if holds(2) || !holds(1) {
                    for id in &one.said {
                        if let (Some(tables), Note::Keys(_, many)) = (self.ranked.remove(id), &mut self.notes[*id].note) {
                            *many = tables;
                        }
                    }
                }
            }
        }
        let sign = match sign {
            "=" if self.turned => "<>",
            "<>" if self.turned => "=",
            _ => sign,
        };
        (!left.from.is_empty() || !right.from.is_empty())
            .then(|| self.note(Note::Compared { left: left.clone(), sign, right: right.clone() }))
    }

    fn term(&mut self, e: &Tree, ctes: &Ctes, scope: &Scope) -> Term {
        let (class, kind) = (e["class"].as_str().unwrap_or_default(), e["type"].as_str().unwrap_or_default());
        match class {
            "COLUMN_REF" => {
                return scope.find(&names(&e["column_names"])).unwrap_or_else(|| Term::known(column(e["column_names"].clone())));
            }
            "SUBQUERY" => {
                let mut value = self
                    .query(&e["subquery"]["node"], ctes, Some(scope))
                    .fields
                    .into_iter()
                    .next()
                    .map(|f| f.term)
                    .unwrap_or_default();
                if e["subquery_type"] == "SCALAR" {
                    let one = |value: &Term| value.from.first().map(|c| c.0).filter(|_| !value.gathered && !value.sum.many);
                    self.crossed.extend(one(&value).filter(|t| !self.test && value.from.iter().all(|c| c.0 == *t)));
                    value.sum.wide |= value.sum.many;
                    return value;
                }
                let child = self.term(&e["child"], ctes, scope);
                let mut both = Term::mixed([&child, &value].into_iter());
                if !e["child"].is_null() {
                    both.said.extend(self.compare(
                        &child,
                        sign(e["comparison_type"].as_str().unwrap_or_default()).unwrap_or("="),
                        &value,
                    ));
                }
                return both;
            }
            // `text -> 'name'` looks like one
            "LAMBDA" if e["expr"]["class"] != "CONSTANT" => {
                let mut names = vec![];
                column_names(&e["lhs"], &mut names);
                let made = names.into_iter().map(|name| Field {
                    term: Term::known(column([name.as_str().into()].into_iter().collect())),
                    name,
                    twice: false,
                });
                let inside = Scope { tables: vec![], made: made.collect(), outer: Some(scope) };
                let body = self.term(&e["expr"], ctes, &inside);
                let whole = |b: &Tree| {
                    let parts = [("lhs", e["lhs"].clone()), ("expr", b.clone()), ("syntax_type", e["syntax_type"].clone())];
                    Tree::node(class, kind, parts)
                };
                let sql = body.sql.iter().map(whole).collect();
                return Term { sql, copy: BTreeSet::new(), ..body };
            }
            "STAR" => return Term::mixed(scope.tables.iter().flat_map(|t| t.fields.iter().map(|f| &f.term).chain(&t.open))),
            _ => {}
        }
        // the expression with a hole for each of its parts
        let mut parts: Vec<(&str, Term)> = vec![];
        self.turned ^= kind == "OPERATOR_NOT";
        let frame = self.frame(e, "", ctes, scope, &mut parts);
        self.turned ^= kind == "OPERATOR_NOT";
        let with = |key: &str| parts.iter().filter(|p| p.0 == key).map(|p| p.1.clone()).collect::<Vec<Term>>();
        let mut whole = Term::mixed(parts.iter().map(|p| &p.1));
        whole.size = 1 + parts.iter().map(|p| p.1.size).sum::<usize>();
        if whole.size <= LONG && parts.iter().all(|p| !p.1.sql.is_empty()) {
            let ways = parts.iter().map(|p| p.1.sql.len()).max().unwrap_or(1);
            whole.sql = (0..ways).map(|i| fill(&frame, &parts, i)).collect();
        }
        let name = low(&e["function_name"]);
        let (given, name) = (with("arguments"), name.as_str());
        whole.sum.shares = shares(class, kind, name, &parts, &whole);
        whole.sum.loose = loose(class, name, e, &parts, whole.sum.loose);
        match class {
            "COMPARISON" => {
                let (a, b) = (with("left"), with("right"));
                whole.said.extend(self.compare(&a[0], sign(kind).unwrap_or("="), &b[0]));
            }
            "BETWEEN" => {
                for (sign, key) in [(">=", "lower"), ("<=", "upper")] {
                    whole.said.extend(self.compare(&with("input")[0], sign, &with(key)[0]));
                }
            }
            "OPERATOR" if kind == "COMPARE_IN" || kind == "COMPARE_NOT_IN" => {
                let all = with("children");
                self.turned ^= kind == "COMPARE_NOT_IN";
                all[1..].iter().for_each(|b| whole.said.extend(self.compare(&all[0], "=", b)));
                self.turned ^= kind == "COMPARE_NOT_IN";
            }
            "OPERATOR" if kind == "OPERATOR_COALESCE" => whole.copy = copies(&with("children")),
            "CASE" => whole.copy = copies(&[with("then_expr"), with("else_expr")].concat()),
            "CAST" => whole.copy = copies(&with("child")),
            "COLLATE" => {
                let inner = with("child");
                whole.copy = copies(&inner);
                // these make two texts the same that are the same to it
                for (_, like) in [("nocase", "lower"), ("noaccent", "strip_accents")]
                    .into_iter()
                    .filter(|(name, _)| low(&e["collation"]).split('.').any(|part| part == *name))
                {
                    let sql = inner[0].sql.iter().map(|e| call(like, &[e])).collect();
                    let whole_ = Term { sql, copy: BTreeSet::new(), ..whole.clone() };
                    whole.said.insert(self.note(Note::Applied { whole: whole_, inner: inner[0].clone() }));
                }
            }
            "WINDOW" => {
                let (by, order) = (with("partitions"), with("expression"));
                let tables = |terms: &[Term]| terms.iter().flat_map(|t| &t.from).map(|c| c.0).collect::<BTreeSet<usize>>();
                // rows in an order are not all the same there
                self.spread.extend(order.iter().flat_map(|t| &t.from));
                self.sort(&order);
                let ranks = ["row_number", "rank", "dense_rank"].contains(&name);
                let all = scope
                    .tables
                    .iter()
                    .flat_map(|t| t.fields.iter().map(|f| f.term.clone()).chain(t.open.clone()))
                    .collect::<Vec<_>>();
                let often =
                    Some(tables(&all)).filter(|t| t.len() == 1).unwrap_or_else(|| tables(if ranks { &order } else { &given }));
                let often = if often.len() == 1 { often } else { BTreeSet::new() };
                let whole_key = [by.as_slice(), &order].concat();
                if !whole_key.is_empty() {
                    whole.said.insert(self.note(Note::Keys(whole_key, BTreeSet::new())));
                }
                if !by.is_empty() {
                    let id = self.note(Note::Keys(by, if ranks { BTreeSet::new() } else { often.clone() }));
                    whole.said.insert(id);
                    if ranks {
                        self.ranked.insert(id, often);
                    }
                }
                // `rows between 6 preceding and current row` are 7 of them, and `lag(day, 6)` looks at the first one of 7
                let rows = |end: &str, by: &str| {
                    whole_number(&e[by]).filter(|_| e[end].as_str().is_some_and(|k| k.ends_with("_ROWS"))).map_or(0, |n| n + 1)
                };
                self.counts.extend([rows("start", "start_expr"), rows("end", "end_expr")]);
                self.counts.extend(
                    e["arguments"]
                        .list()
                        .iter()
                        .filter(|_| BESIDE.contains(&name) || name == "ntile")
                        .filter_map(|a| whole_number(&a["expression"]))
                        .map(|n| n + 1),
                );
            }
            _ => {}
        }
        let whens =
            [with("when_expr"), with("filter"), with("filter_expr"), given[..usize::from(name == "if")].to_vec()].concat();
        if !self.test && !whens.is_empty() {
            let first = if name == "if" { &e["arguments"][0]["expression"] } else { &Tree::Nothing };
            let places = e["case_checks"].list().iter().map(|c| &c["when_expr"]).chain([first, &e["filter"], &e["filter_expr"]]);
            // `case a when 1` has no place for `a = 1`, but one for the 1
            let at = |e: &Tree| e["query_location"].as_usize().filter(|at| *at < usize::MAX);
            let places = places.filter(|e| !e.is_null()).map(|e| at(e).or(at(&e["right"])).unwrap_or(0)).collect();
            whole.said.insert(self.note(Note::Branches(taken(&whens), places)));
        }
        if let Some(n) = parts_of_one(name, &given) {
            given.iter().flat_map(|term| &term.from).for_each(|c| {
                let most = self.units.entry(*c).or_insert(n);
                *most = n.max(*most);
            });
        }
        if name == "nullif" && given.len() == 2 {
            whole.said.extend(self.compare(&given[0], "<>", &given[1]));
        }
        // what is looked for in a list: one text, or any of several
        if HOLDS.contains(&name) && given.len() == 2 {
            let one = Term {
                sql: given[0].sql.iter().map(|all| element(all, "1")).collect(),
                copy: BTreeSet::new(),
                ..given[0].clone()
            };
            let several = given[1]
                .sql
                .iter()
                .filter(|e| low(&e["function_name"]) == "list_value")
                .flat_map(|e| e["arguments"].list())
                .map(|a| a["expression"].clone())
                .collect::<Vec<Tree>>();
            let what = if several.is_empty() { given[1].clone() } else { Term { sql: several, ..given[1].clone() } };
            whole.said.extend(self.compare(&one, "=", &what));
        }
        if name == "unnest" {
            // a row for each element, and there can be several: the first one stands for them
            let long = given.first().map(|t| Term {
                sql: t.sql.iter().map(|e| call("len", &[e])).collect(),
                copy: BTreeSet::new(),
                ..t.clone()
            });
            whole.said.extend(long.and_then(|long| self.compare(&long, ">", &Term::known(number("1")))));
            whole.sql = given.first().map(|t| t.sql.iter().map(|all| element(all, "1")).collect()).unwrap_or_default();
        } else if class == "FUNCTION" || class == "WINDOW" {
            if let Some(first) = given.first().filter(|_| name == "count" && e["distinct"] == true) {
                self.counted.extend(&first.from);
            }
            if let Some(first) = given.first().filter(|_| !self.test) {
                if ["sum", "avg", "mean", "median"].contains(&name) {
                    self.amounts.extend(if first.copy.is_empty() { &first.from } else { &first.copy });
                }
                match name {
                    "min" | "max" => self.limits.extend(&first.from),
                    "sum" | "avg" | "mean" | "count" | "string_agg" | "list" | "array_agg" => self.spread.extend(&first.from),
                    _ if [&MIDDLE[..], &SPREAD].iter().any(|all| all.contains(&name)) => self.spread.extend(&first.from),
                    _ => {}
                }
            }
            whole.sum.added |= name == "list_sum" && whole.sum.many;
            let again = name == "sum" && whole.sum.wide;
            whole.sum.wide |= class == "WINDOW";
            if SAME.contains(&name) || BESIDE.contains(&name) {
                whole.sum.added |= name == "sum";
                whole.sum.joined |= again;
                whole.sum.many = true;
                whole.gathered = true;
                whole.counts |= name == "sum" && e["arguments"].list().first().is_some_and(|a| flag(&a["expression"]));
                whole.sql = given.first().map(|t| t.sql.clone()).unwrap_or_default();
                whole.copy = given
                    .first()
                    .filter(|_| {
                        !["sum", "avg", "mean", "string_agg", "listagg", "group_concat"].contains(&name)
                            && !MIDDLE.contains(&name)
                    })
                    .map(|t| t.copy.clone())
                    .unwrap_or_default();
                return whole;
            } else if COUNT.contains(&name) || class == "WINDOW" {
                whole.sum.added |= COUNTED.contains(&name);
                whole.sum.many = true;
                whole.counts = true;
                whole.sql = vec![number("1")];
                return whole;
            } else if GATHER.contains(&name) {
                whole.sum.many = true;
                let one = |a: &Tree| call("list_value", &[a]);
                whole.sql = given.first().map(|t| t.sql.iter().map(one).collect()).unwrap_or_default();
                return whole;
            } else if ["if", "ifnull", "nvl", "nullif", "greatest", "least"].contains(&name) {
                whole.copy = copies(
                    &given[usize::from(name == "if").min(given.len())..if name == "nullif" {
                        1.min(given.len())
                    } else {
                        given.len()
                    }],
                );
            }
        }
        let changes = ["FUNCTION", "CAST", "LAMBDA"].contains(&class)
            || class == "OPERATOR"
                && !["COMPARE_IN", "COMPARE_NOT_IN", "OPERATOR_NOT", "OPERATOR_IS_NULL", "OPERATOR_IS_NOT_NULL"].contains(&kind);
        if let Some((_, inner)) = parts.iter().find(|p| !p.1.from.is_empty()).filter(|_| changes && !whole.sql.is_empty()) {
            whole.said.insert(self.note(Note::Applied { whole: whole.clone(), inner: inner.clone() }));
        }
        whole
    }

    /// The expression without its parts, which go into a list under the name of their place.
    fn frame<'v>(
        &mut self,
        value: &'v Tree,
        place: &'v str,
        ctes: &Ctes,
        scope: &Scope,
        parts: &mut Vec<(&'v str, Term)>,
    ) -> Tree {
        const LEFT_OUT: [&str; 3] = ["query_location", "query_location_length", "alias"];
        let mut part = |this: &mut Origin, value: &'v Tree, place: &'v str| {
            if !is_expression(value) {
                return this.frame(value, place, ctes, scope, parts);
            }
            let term = if value["class"] == "CONSTANT" {
                Term::known(this.frame(value, place, ctes, scope, parts))
            } else {
                this.term(value, ctes, scope)
            };
            parts.push((place, term));
            Tree::Hole(parts.len() - 1)
        };
        match value {
            Tree::Map(all) => {
                // the expression inside `{"expression": …}` goes by the name of the list that it is in, unless that is an order
                let name = |key: &'static str| if key == "expression" && place == "arguments" { place } else { key };
                let kept = all.iter().filter(|(key, _)| !LEFT_OUT.contains(key));
                Tree::Map(kept.map(|(key, v)| (*key, part(self, v, name(key)))).collect())
            }
            Tree::List(all) => all.iter().map(|v| part(self, v, place)).collect(),
            other => other.clone(),
        }
    }
}

/// Rows of one table stand beside those of another after a join, and each of them can be there several times.
fn beside(tables: &mut [Table], node: usize) {
    let from =
        |t: &mut Table| t.terms().flat_map(|t| t.from.iter().map(|c| c.0).collect::<Vec<_>>()).collect::<BTreeSet<usize>>();
    let all: Vec<BTreeSet<usize>> = tables.iter_mut().map(from).collect();
    for (i, table) in tables.iter_mut().enumerate().filter(|_| all.len() > 1) {
        for sum in table.terms().map(|t| &mut t.sum) {
            sum.joined = true;
            for share in sum.shares.iter_mut().flatten() {
                share.before.extend(all[..i].iter().flatten());
                share.after.extend(all[i + 1..].iter().flatten());
                share.at.insert(node);
            }
        }
    }
}

/// The one table that all of it comes from, row by row.
fn only(tables: &[Table]) -> Option<usize> {
    let [table] = tables else { return None };
    let from: BTreeSet<usize> = table.all().flat_map(|t| &t.from).map(|c| c.0).collect();
    from.first().copied().filter(|t| *t < FIXED && from.len() == 1 && !table.all().any(|t| t.gathered || t.sum.many))
}

/// What stands on either side of the comparisons.
fn sides_of<'v>(e: &'v Tree, found: &mut Vec<&'v Tree>) {
    if e["class"] == "COMPARISON" {
        found.extend([&e["left"], &e["right"]])
    } else {
        e["children"].list().iter().for_each(|c| sides_of(c, found))
    }
}

/// Does the function appear in it?
fn calls(e: &Tree, name: &str) -> bool {
    low(&e["function_name"]) == name || e.parts().any(|(key, part)| key != "subquery" && calls(part, name))
}

fn constant(kind: &str, text: &str) -> Tree {
    Tree::node("CONSTANT", "VALUE_CONSTANT", [("literal", Tree::map([("kind", kind.into()), ("text", text.into())]))])
}

fn number(text: &str) -> Tree {
    constant("INTEGER", text)
}

/// A column by its name, and what may follow: the fields of a struct.
fn column(names: Tree) -> Tree {
    Tree::node("COLUMN_REF", "COLUMN_REF", [("column_names", names)])
}

fn operator<const N: usize>(kind: &str, children: [Tree; N]) -> Tree {
    Tree::node("OPERATOR", kind, [("children", children.into_iter().collect())])
}

fn call(name: &str, arguments: &[&Tree]) -> Tree {
    let parts = [
        ("function_name", name.into()),
        ("is_operator", Tree::Flag(!name.starts_with(char::is_alphabetic))),
        ("order_bys", Tree::map([("type", "ORDER_MODIFIER".into())])),
        ("arguments", arguments.iter().map(|a| Tree::map([("expression", Tree::clone(a))])).collect()),
        ("qualified_name", Tree::map([("path", [name.into()].into_iter().collect())])),
    ];
    Tree::node("FUNCTION", "FUNCTION", parts)
}

fn true_of(a: usize, sign: &str, b: usize) -> bool {
    match sign {
        "=" => a == b,
        "<>" => a != b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        _ => a >= b,
    }
}

/// Does a condition add rows up, or ask for more than two of them, as `having count(*) < 90` does?
fn several(e: &Tree) -> bool {
    calls(e, "sum") || whole_number(e).is_some_and(|n| n > 2) || e.parts().any(|(_, part)| several(part))
}

fn whole_number(e: &Tree) -> Option<usize> {
    e["literal"]["text"].as_str().filter(|_| e["literal"]["kind"] == "INTEGER")?.parse().ok()
}

/// Conditions that have to be true at once, for each part of a union.
fn together(all: &[Term]) -> Vec<Tree> {
    if let [one] = all {
        return one.sql.clone();
    }
    let ways = if all.iter().any(|t| t.sql.is_empty()) { 0 } else { all.iter().map(|t| t.sql.len()).max().unwrap_or(0) };
    let every = |i: usize| all.iter().map(|t| t.sql[i % t.sql.len()].clone()).collect();
    (0..ways).map(|i| Tree::node("CONJUNCTION", "CONJUNCTION_AND", [("children", every(i))])).collect()
}

/// `case when … then … else 0 end`
fn choice(checks: impl Iterator<Item = (Tree, Tree)>) -> Tree {
    let checks = checks.map(|(when, then)| Tree::map([("when_expr", when), ("then_expr", then)])).collect();
    Tree::node("CASE", "CASE_EXPR", [("case_checks", checks), ("else_expr", number("0"))])
}

/// The number of the first condition that is true.
fn taken(whens: &[Term]) -> Term {
    let ways = if whens.iter().any(|t| t.sql.is_empty()) { 0 } else { whens.iter().map(|t| t.sql.len()).max().unwrap_or(0) };
    let check = |(n, when): (usize, &Tree)| (when.clone(), number(&(n + 1).to_string()));
    let case = |i: usize| choice(whens.iter().map(|when| &when.sql[i % when.sql.len()]).enumerate().map(check));
    Term { sql: (0..ways).map(case).collect(), ..Term::mixed(whens.iter()) }
}

/// `1`, `case when paid then 1 else 0 end` and `(status = 'paid')::int`: who adds that up counts rows.
fn flag(e: &Tree) -> bool {
    match e["class"].as_str() {
        Some("CONSTANT") => true,
        Some("CASE") => {
            e["case_checks"].list().iter().all(|c| flag(&c["then_expr"])) && (e["else_expr"].is_null() || flag(&e["else_expr"]))
        }
        Some("CAST") => ["COMPARISON", "CONJUNCTION"].iter().any(|c| e["child"]["class"] == *c),
        _ => false,
    }
}

/// `0`, `null` and the like: it adds nothing.
fn nothing(e: &Tree) -> bool {
    match e["class"].as_str() {
        Some("CAST") => nothing(&e["child"]),
        Some("CONSTANT") => {
            e["literal"]["kind"] == "NULL_LITERAL" || e["literal"]["text"].as_str().is_some_and(|t| t.parse() == Ok(0.0))
        }
        _ => false,
    }
}

/// What a number is added up from. An expression over one table is itself what each of its rows adds, and a product of two tables what each
/// pair of rows does. After rows were added up, only what keeps the parts in proportion can be followed.
fn shares(class: &str, kind: &str, name: &str, parts: &[(&str, Term)], whole: &Term) -> Option<Vec<Share>> {
    let with = |keys: &[&str]| parts.iter().filter(|p| keys.contains(&p.0)).map(|p| &p.1).collect::<Vec<&Term>>();
    // any of these, so it is no more than all of them together
    let any = |terms: &[&Term]| {
        let mut all: Vec<Share> = vec![];
        for term in terms.iter().filter(|t| !matches!(&t.sql[..], [e] if nothing(e))) {
            term.sum.shares.clone()?.into_iter().for_each(|s| {
                if !all.contains(&s) {
                    all.push(s)
                }
            });
        }
        // each row of one table adds the most of these, or the least
        let alike = |s: &Share| (&s.tables, &s.before, &s.after) == (&all[0].tables, &all[0].before, &all[0].after);
        if all.len() > 1 && all.iter().all(alike) && terms.iter().all(|t| t.sum.shares.as_ref().is_none_or(|s| s.len() < 2)) {
            let zero = number("0");
            let of = |name: &str| call(name, &all.iter().map(|s| &s.sql).chain([&zero]).collect::<Vec<_>>());
            let gone = all.iter().any(|s| s.gone);
            return Some(["greatest", "least"].map(|name| Share { sql: of(name), gone, ..all[0].clone() }).to_vec());
        }
        Some(all)
    };
    let turned = |term: &Term, how: &dyn Fn(&Tree) -> Tree| {
        Some(term.sum.shares.as_ref()?.iter().map(|s| Share { sql: how(&s.sql), ..s.clone() }).collect::<Vec<Share>>())
    };
    // an expression over the rows of one table goes through the same joins as its parts
    let own = |table: usize, sql: Tree| {
        let all: Vec<&Share> = parts.iter().flat_map(|p| p.1.sum.shares.iter().flatten()).collect();
        let every = |of: fn(&Share) -> &BTreeSet<usize>| all.iter().flat_map(|s| of(s)).copied().collect::<BTreeSet<usize>>();
        // a table that was joined to itself: two of its rows can have a part in this
        let (before, after) = (every(|s| &s.before), every(|s| &s.after));
        let twin = (before.contains(&table) || after.contains(&table))
            && all.iter().any(|s| (&s.before, &s.after) != (&all[0].before, &all[0].after));
        (!twin).then(|| {
            vec![Share { tables: [table].into(), sql, before, after, at: every(|s| &s.at), gone: all.iter().any(|s| s.gone) }]
        })
    };
    let fixed = |t: &Term| t.from.is_empty() && t.sql.len() == 1 && !t.sum.many;
    let given = with(&["arguments"]);
    let made = ["FUNCTION", "WINDOW"].contains(&class);
    if made && [&SAME[..], &BESIDE, &GATHER].iter().any(|all| all.contains(&name)) {
        return given.first()?.sum.shares.clone();
    }
    let of = |term: &Term| {
        term.from
            .first()
            .map(|c| c.0)
            .filter(|t| *t < FIXED && !term.sum.many && term.sql.len() == 1 && term.from.iter().all(|c| c.0 == *t))
    };
    if made && COUNTED.contains(&name) {
        let (one, table) = (given.first()?, of(given.first()?)?);
        let when = if name == "count" { operator("OPERATOR_IS_NOT_NULL", [one.sql[0].clone()]) } else { one.sql[0].clone() };
        return own(table, choice([(when, number("1"))].into_iter()));
    }
    if class == "WINDOW" || made && [&COUNT[..], &SPREAD].iter().any(|all| all.contains(&name)) {
        return None;
    }
    if let Some(one) = of(whole).and_then(|table| own(table, whole.sql[0].clone())) {
        return Some(one);
    }
    match (class, name, &given[..]) {
        ("CAST", ..) => with(&["child"]).first()?.sum.shares.clone(),
        ("CASE", ..) => any(&with(&["then_expr", "else_expr"])),
        ("OPERATOR", ..) if kind == "OPERATOR_COALESCE" => any(&with(&["children"])),
        ("FUNCTION", "ifnull" | "nvl" | "greatest" | "least", _) => any(&given),
        ("FUNCTION", "if", [_, rest @ ..]) => any(rest),
        ("FUNCTION", "nullif" | "round" | "floor" | "trunc" | "list_sum", [first, ..]) => first.sum.shares.clone(),
        ("FUNCTION", "+" | "-", [a, b]) if fixed(a) || fixed(b) => {
            let (one, turn) = if fixed(b) { (a, false) } else { (b, name == "-") };
            if turn { turned(one, &|e| call("-", &[e])) } else { one.sum.shares.clone() }
        }
        ("FUNCTION", "+", _) => given.iter().map(|t| t.sum.shares.clone()).collect::<Option<Vec<_>>>().map(|all| all.concat()),
        ("FUNCTION", "-", [one]) => turned(one, &|e| call("-", &[e])),
        ("FUNCTION", "-", [a, b]) => Some([a.sum.shares.clone()?, turned(b, &|e| call("-", &[e]))?].concat()),
        ("FUNCTION", "*", [a, b]) if fixed(a) || fixed(b) => {
            let (one, by) = if fixed(b) { (a, b) } else { (b, a) };
            turned(one, &|e| call("*", &[e, &by.sql[0]]))
        }
        ("FUNCTION", "/", [a, b]) if fixed(b) => turned(a, &|e| call("/", &[e, &b.sql[0]])),
        // the sum of some rows times the sum of others is the sum of all pairs
        ("FUNCTION", "*", [a, b]) if a.sum.loose + b.sum.loose == 0.0 => {
            let (left, right) = (a.sum.shares.as_ref()?, b.sum.shares.as_ref()?);
            left.iter()
                .flat_map(|x| right.iter().map(move |y| (x, y)))
                .map(|(x, y)| paired(x, y, call("*", &[&x.sql, &y.sql])))
                .collect()
        }
        ("FUNCTION", "/", [a, b]) if of(b).is_some() => {
            let below = b.sum.shares.as_ref()?.first()?;
            a.sum.shares.as_ref()?.iter().map(|x| paired(x, below, call("/", &[&x.sql, &b.sql[0]]))).collect()
        }
        _ => None,
    }
}

/// What each row of one table adds together with each row of another.
fn paired(a: &Share, b: &Share, sql: Tree) -> Option<Share> {
    let tables = &a.tables | &b.tables;
    let (before, after) = (&(&a.before | &b.before) - &tables, &(&a.after | &b.after) - &tables);
    (a.tables.is_disjoint(&b.tables) && tables.len() < 4).then(|| Share {
        tables,
        sql,
        before,
        after,
        at: &a.at | &b.at,
        gone: a.gone && b.gone,
    })
}

/// How much a number can have grown because it was rounded, or because a constant was added to it.
fn loose(class: &str, name: &str, e: &Tree, parts: &[(&str, Term)], before: f64) -> f64 {
    let number = |e: &Tree| e["literal"]["text"].as_str().and_then(|t| t.parse::<f64>().ok());
    let given = |i: usize| number(&e["arguments"][i]["expression"]);
    let digits = match (class, name) {
        ("CAST", _) => {
            let kind = low(&e["type_expr"]["type_name"]);
            if kind.contains("int") {
                Some(0.0)
            } else {
                ["decimal", "numeric"].contains(&kind.as_str()).then(|| number(&e["type_expr"]["children"][1]).unwrap_or(3.0))
            }
        }
        ("FUNCTION", "round") => Some(given(1).unwrap_or(0.0)),
        ("FUNCTION", "*") => {
            return before * parts.iter().filter_map(|p| number(p.1.sql.first()?)).map(f64::abs).product::<f64>();
        }
        ("FUNCTION", "/") => return before / given(1).map_or(1.0, f64::abs).max(1e-9),
        ("FUNCTION", "+" | "-") => {
            return before + parts.iter().filter_map(|p| number(p.1.sql.first()?)).map(f64::abs).sum::<f64>();
        }
        _ => None,
    };
    before + digits.map_or(0.0, |d| 0.51 * 0.1f64.powf(d))
}

/// An element of a list: `1` is the first, `-1` the last.
fn element(list: &Tree, at: &str) -> Tree {
    operator("ARRAY_EXTRACT", [list.clone(), number(at)])
}

fn fill(frame: &Tree, parts: &[(&str, Term)], way: usize) -> Tree {
    match frame {
        Tree::Hole(part) => {
            let sql = &parts[*part].1.sql;
            sql[way % sql.len()].clone()
        }
        Tree::Map(all) => Tree::Map(all.iter().map(|(key, v)| (*key, fill(v, parts, way))).collect()),
        Tree::List(all) => all.iter().map(|v| fill(v, parts, way)).collect(),
        other => other.clone(),
    }
}

/// What it is a copy of, if every part is one.
fn copies(parts: &[Term]) -> BTreeSet<Col> {
    if parts.iter().all(|t| t.from.is_empty() || !t.copy.is_empty()) {
        parts.iter().flat_map(|t| t.copy.iter().copied()).collect()
    } else {
        BTreeSet::new()
    }
}

/// The rows of one table and those of another below them.
fn both(mut first: Table, second: &Table, by_name: bool) -> Table {
    first.rows = None;
    for (i, field) in first.fields.iter_mut().enumerate() {
        let other = if by_name { second.column(&field.name) } else { second.fields.get(i).map(|f| &f.term) };
        let Some(other) = other.or(second.open.as_ref()) else { continue };
        let term = &mut field.term;
        term.copy = copies(&[term.clone(), other.clone()]);
        term.from.extend(&other.from);
        term.said.extend(&other.said);
        term.size = term.size.max(other.size);
        term.gathered |= other.gathered;
        term.counts |= other.counts;
        let shares = |t: &Term| {
            if !t.sql.is_empty() && t.sql.iter().all(nothing) { Some(vec![]) } else { t.sum.shares.clone() }
        };
        let (own, more) = (shares(term), shares(other));
        term.sum.with(&other.sum);
        term.sum.shares = own.zip(more).map(|(own, more)| {
            // the same rows once more
            let (twice, new): (Vec<Share>, Vec<Share>) =
                more.into_iter().partition(|s| own.iter().any(|o| (&o.tables, &o.sql) == (&s.tables, &s.sql)));
            term.sum.joined |= !twice.is_empty();
            [own, new].concat()
        });
        if other.sql.is_empty() || term.sql.is_empty() {
            term.sql.clear()
        } else {
            term.sql.extend(other.sql.iter().take(8usize.saturating_sub(term.sql.len())).cloned())
        }
    }
    if by_name {
        let new: Vec<Field> = second.fields.iter().filter(|f| first.column(&f.name).is_none()).cloned().collect();
        first.fields.extend(new);
    }
    first
}

fn column_names(e: &Tree, found: &mut Vec<String>) {
    found.extend(names(&e["column_names"]));
    e.parts().for_each(|(_, part)| column_names(part, found));
}

fn sign(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "COMPARE_EQUAL" | "COMPARE_NOT_DISTINCT_FROM" => "=",
        "COMPARE_NOTEQUAL" | "COMPARE_DISTINCT_FROM" => "<>",
        "COMPARE_LESSTHAN" => "<",
        "COMPARE_LESSTHANOREQUALTO" => "<=",
        "COMPARE_GREATERTHAN" => ">",
        "COMPARE_GREATERTHANOREQUALTO" => ">=",
        _ => return None,
    })
}
