//! What differs between databases: one trait, and one file for each database. Nothing outside of this folder asks which database it is.
//!
//! No method has a body here. Where a missing value is sorted, which of two texts is the smaller one, which days there are, what is
//! rounded and how: one database does it otherwise than the next, in silence, and a new one must not inherit it. Without an answer to
//! one of these questions it does not compile. What two databases write in the same way is a function below, and each of them says that
//! it uses it.
//!
//! An operation is as large as the difference. The newest version of each row is a whole SELECT, because one database packs the row
//! and another one has `DISTINCT ON`; and all that a run writes is one operation, because not every database can hold it in one transaction.
//!
//! The rest is written once, and every database here has to understand it: names in double quotes, `WITH`, `JOIN` and `LEFT JOIN`,
//! `IN (SELECT ...)` with several columns, `EXCEPT ALL`, `CASE`, `coalesce`, `nullif`, `greatest`, `least`, `concat`, `count(DISTINCT x)`,
//! `FILTER (WHERE ...)` behind an aggregate, `OVER (PARTITION BY ... ORDER BY ... ROWS BETWEEN ...)`, and a name that the SELECT gives in its own
//! `GROUP BY` and `ORDER BY`. Two texts are the same if their bytes are, and only then.

mod click;
mod duck;
mod merge_tree;

use serde_json::Value;

use crate::ast::Own;
use crate::check::Ty;
use crate::fault::Result as Checked;
use crate::refresh::HOUSE;
use crate::world::Cell;

pub type Db = &'static dyn Database;

/// All of them; the first one is used where nobody asks for another.
pub static ALL: [Db; 2] = [&duck::Duck, &click::Click];

/// `duck`, `click`
pub fn named(word: &str) -> Option<Db> {
    ALL.iter().copied().find(|d| d.about().word == word)
}

/// Does one of them want this name in quotes?
pub fn reserved(name: &str) -> bool {
    ALL.iter().any(|d| d.about().reserved.split_whitespace().any(|w| name.eq_ignore_ascii_case(w)))
}

/// In a text that is written for this database: does a backslash inside of quotes take what follows it as it stands? A text for
/// all of them (`sql"""..."""`) has to do without.
pub fn backslash(word: &str) -> bool {
    named(word).is_some_and(|d| d.about().backslash)
}

/// `stored click"""..."""`: is it said for a database that can choose, and is there nothing in it that can make a number wrong?
pub fn storage(own: &Own, key: &[String], thing: Option<&str>) -> Checked<()> {
    named(&own.engine).map_or_else(|| Err(merge_tree::nothing_to_choose(own)), |d| d.storage(own, key, thing))
}

/// What is so in a database, and needs no SQL to say it.
pub struct About {
    /// what a program and the command line call it: `duck.median(x)`, `--click`
    pub word: &'static str,
    /// what people call it
    pub title: &'static str,
    /// its program on this machine, and the variable that says where that is
    pub program: &'static str,
    pub variable: &'static str,
    /// how its program calls a database that is only in memory
    pub memory: &'static str,
    /// so many programs may ask one database at the same time
    pub readers: usize,
    /// a backslash inside of quotes takes what follows it as it stands
    pub backslash: bool,
    /// `Country` and `country` are two columns
    pub exact_names: bool,
    /// a table that an object makes holds rows of its own, never those of another table
    pub tables_are_copies: bool,
    /// a column can be called otherwise also where the table is sorted by it
    pub renames_keys: bool,
    /// words behind the name of an aggregate that make another one of it: `sumIf`
    pub endings: &'static [&'static str],
    /// what it says about its functions: `many:` rows to one, `window:`, `moody:` (another answer tomorrow), `rows:` (what stands beside them)
    pub functions: &'static str,
    /// what a session needs so that a missing partner is a gap and not a zero; and the same behind one query
    pub settings: &'static str,
    pub query_end: &'static str,
    /// words that it does not take for the name of a column
    pub reserved: &'static str,
    /// columns that it keeps beside those of a table; no program can have them
    pub beside: &'static [&'static str],
    /// what its program writes before the words of an error that a script raised
    pub raised: &'static str,
}

/// The functions of the language, `day` and the longer times aside. A new one does not compile before every database has it.
macro_rules! functions {
    ($($fun:ident $name:literal,)*) => {
        #[derive(Clone, Copy, Debug)]
        pub enum Fun { $($fun),* }

        impl Fun {
            pub fn named(word: &str) -> Option<Fun> {
                match word {
                    $($name => Some(Fun::$fun),)*
                    _ => None,
                }
            }
            pub fn name(self) -> &'static str {
                match self { $(Fun::$fun => $name),* }
            }
        }
    };
}

functions! {
    Abs "abs",
    Ceil "ceil",
    Concat "concat",
    Date "date",
    Float "float",
    Floor "floor",
    Greatest "greatest",
    Hour "hour",
    Int "int",
    Least "least",
    Length "length",
    Lower "lower",
    Replace "replace",
    Round "round",
    Substr "substr",
    Text "text",
    Trim "trim",
    Upper "upper",
    Weekday "weekday",
}

/// How one table lies on the disk, in the words of its author.
#[derive(Clone, Debug)]
pub struct Kept {
    /// what stands behind `CREATE TABLE name`
    pub make: String,
    /// what is added to the table while it is still empty
    pub after: Vec<String>,
    /// the same for a table that is always made whole: it needs no versions of a row
    pub whole: String,
    /// a fingerprint: is it stored as before?
    pub print: String,
}

/// How far a source was read.
pub struct Seen {
    pub source: String,
    pub by: String,
    pub upto: String,
    pub before: u64,
    pub at: u64,
    pub since: String,
    pub print: String,
}

/// One table that a run brings up to date. The rows as they are now are in `{temp}_new`, those before in `{temp}_old`, and the keys
/// of those that differ in `{temp}_chg`.
pub struct Write {
    pub table: String,
    pub temp: String,
    pub key: Vec<String>,
    pub cols: Vec<String>,
    /// a condition: the key of this row is one of `{temp}_chg`
    pub changed: String,
    /// a part of its key may be missing
    pub nulls: bool,
    /// its columns are those that it had: only what differs is written. Otherwise the table is made anew
    pub same: bool,
    pub stored: Option<Kept>,
}

/// One step of a run, in the order in which they have to happen. What a question reads of a table that a step before it has changed is
/// what `touched` says, so that all questions can also be asked before anything is written.
pub enum Act {
    /// it changes nothing that stays: comments, temporary tables, questions whose answers the run gives back; and those that stop it
    Ask(String),
    /// columns that nobody needs any more, and those that are called otherwise now: before, for a moment, now. Two of them may have
    /// changed their names with each other
    Reshape { table: String, drop: Vec<String>, rename: Vec<[String; 3]> },
    /// a table that people read, under this name, is written next; so far a view was called like this
    Place { name: String, was_view: bool },
    Write(Write),
    /// what people read is a view; so far a table was called like this
    View { name: String, sql: String, was_table: bool },
    /// a line of the memory; of several with one name the one with the highest version holds
    Note { name: String, text: String, version: u64 },
    /// nobody speaks of it any more: its line, and the table itself if only this compiler reads it
    Forget { name: String, ours: bool },
    /// how far each source was read; what the last run said about any of them holds no longer
    Seen(Vec<Seen>),
}

/// A table that is made beside the one that people read.
pub struct Beside {
    pub name: String,
    /// where it is made: `mart.daily__new`
    pub new: String,
    pub sql: String,
    pub key: Vec<String>,
    pub cols: Vec<String>,
    pub stored: Option<Kept>,
}

/// One step of a script for whoever runs the SQL themselves.
pub enum Step {
    Ask(String),
    Beside(Beside),
    /// everything holds: each table made so far takes the place of its old one
    Swap,
}

pub trait Database: Sync {
    fn about(&self) -> &'static About;

    // ---- running ----

    /// Runs a script in one session and gives back the rows of its questions, in order. `read`: it only looks, so that others can look as well.
    fn run(&self, db: &str, read: bool, script: &str) -> Result<Vec<Value>, String>;

    // ---- types ----

    /// The type of a column that holds these values.
    fn type_name(&self, ty: Ty) -> &'static str;
    /// A list of this type.
    fn list_of(&self, one: &str) -> String;
    /// A type without what only says how it is kept, or that a value may be missing.
    fn bare_type(&self, ty: &str) -> String;
    /// The word of the language for a type of this database; nothing if it has none.
    fn family(&self, ty: &str) -> Option<&'static str>;

    // ---- constants ----

    fn text(&self, t: &str) -> String;
    /// A number as a program writes it. 1.2 is exact, no float: a sum of cents must not drift.
    fn number(&self, n: &str) -> String;
    /// Any day from 0001-01-01 to 9999-12-31, in a type that holds it.
    fn day(&self, d: &str) -> String;
    /// A day as a program says it. It is compared with columns, and has to find itself in any type that this database keeps days in.
    fn said_day(&self, d: &str) -> String;
    /// A point in time in UTC, with so many digits behind the seconds.
    fn moment(&self, t: &str, digits: usize) -> String;
    /// No value of this type: both arms of a union must agree.
    fn nothing(&self, ty: Ty) -> String;
    /// A value of a tiny database, `v` as standard SQL writes it: `'A'`, `1.50`, `DATE '2026-03-10'`, `NULL`; `ty` is its word in the language.
    fn constant(&self, v: &str, ty: &str) -> String;
    /// Some value of a type that only this database has.
    fn some_value(&self, ty: &str) -> String;
    /// A map with these keys and values.
    fn map(&self, pairs: &[(String, String)]) -> String;
    /// A value with these parts: their names, their values.
    fn record(&self, parts: &[(String, String)]) -> String;
    /// A value that came back from this database, as it reads it.
    fn own_value(&self, v: &Value) -> String;

    // ---- numbers ----

    fn real(&self, x: &str) -> String;
    /// A number of a report in its own type, whatever the database made of it on the way. It may be missing.
    fn cast(&self, v: &str, ty: Ty) -> String;
    /// Two exact numbers multiplied, with all the digits of the result.
    fn product(&self, a: &str, b: &str) -> String;
    /// `a % b`: exact for exact numbers, with the sign of `a`; by zero it is nothing.
    fn rest(&self, a: &str, b: &str, types: [Ty; 2]) -> String;
    /// Values of which one is taken: they need one type. `bare`: those that are written as a number.
    fn agree(&self, v: Vec<String>, bare: &[Option<String>], types: &[Ty]) -> Vec<String>;
    /// A sum of whole numbers is a whole number.
    fn whole_sum(&self, v: &str) -> String;
    /// An average is a float, also that of exact numbers.
    fn average(&self, v: &str) -> String;
    /// Whole numbers of several widths meet in one CASE.
    fn wide(&self, v: &str) -> String;
    /// How often a whole number fits into another one.
    fn div(&self, a: &str, n: u64) -> String;
    /// Is this float no number, or none that has an end?
    fn no_number(&self, x: &str) -> String;
    /// A float with so many digits as two sums of the same rows have in common.
    fn digits(&self, x: &str) -> String;
    /// The one in the middle.
    fn median(&self, x: &str) -> String;

    // ---- functions of the language ----

    /// What each of them means is written in `docs/reference.md`, section 12. `ty`: the types of the arguments; `zone`: where the hours of
    /// this program are. A day of the week is asked of a day, and `greatest` and `least` never of something that is missing.
    fn function(&self, f: Fun, a: &[String], ty: &dyn Fn(usize) -> Ty, zone: &str) -> String;

    // ---- time ----

    /// The day of a moment, in this zone or in that of the session, which is UTC.
    fn day_of(&self, x: &str, zone: Option<&str>) -> String;
    /// The first day of the week (a Monday), month, quarter or year of a day.
    fn begin(&self, word: &str, d: &str) -> String;
    /// Days with `+` and `-`, where the bare signs would not do.
    fn days(&self, op: &str, a: &str, b: &str, types: [Ty; 2]) -> Option<String>;
    /// Does `to` come at most so many days after `from`, to the last fraction of a second? `whole`: both are days.
    fn within(&self, from: &str, to: &str, days: u32, whole: bool) -> String;
    /// So many seconds lie between two moments.
    fn seconds(&self, from: &str, to: &str) -> String;
    /// One row for each day of a span; to stand in a SELECT.
    fn each_day(&self, lo: &str, hi: &str) -> String;
    /// The day that lies so many days, weeks, months, quarters or years before this one.
    fn earlier(&self, d: &str, word: &str, n: u32) -> String;
    /// The rows of a window that lie at most so many days before this one, by days.
    fn last_days(&self, n: u32) -> String;
    /// `x` and an interval: `later("since__", 1, "MONTH")`.
    fn later(&self, x: &str, n: u32, unit: &str) -> String;
    fn sooner(&self, x: &str, n: u32, unit: &str) -> String;
    /// So many days before a moment that is an expression.
    fn days_before(&self, t: &str, n: u32) -> String;
    /// So many days before a moment that was read from this database.
    fn long_before(&self, t: &str, n: u32) -> String;
    /// So many minutes after a moment, `n` is an expression.
    fn minutes_after(&self, t: &str, n: &str) -> String;
    /// A moment as text, in UTC.
    fn clock_text(&self, x: &str) -> String;
    /// The time or the number by which rows arrive, as a text that `Gen::arrival` reads. `time`: it is a moment.
    fn arrival_text(&self, x: &str, time: bool) -> String;

    // ---- texts ----

    /// A text where its order matters: it is compared with `<`, sorted by, or the smallest one is taken. Texts go by their bytes, `B`
    /// comes before `a`, whatever language the server speaks.
    fn by_bytes(&self, x: &str) -> String;
    /// Any value as text.
    fn as_text(&self, x: &str) -> String;
    /// The same of one that may be missing, or of a type that nobody knows.
    fn maybe_text(&self, x: &str) -> String;
    /// The value itself, without the type of one that may be missing.
    fn there(&self, x: &str) -> String;
    /// Is it like this pattern? `%` is any text and `_` one letter, and a backslash takes the sign behind it as it stands.
    fn like(&self, x: &str, not: bool, pattern: &str) -> String;
    /// Does the pattern fit anywhere? It is written as RE2 reads it, with `\p{L}` and `\x{200b}`.
    fn matches(&self, x: &str, pattern: &str) -> String;
    /// Every place that fits, replaced.
    fn replaced(&self, x: &str, pattern: &str, with: &str) -> String;
    /// What is left of a key when capitals, blanks, dots and leading zeros do not matter.
    fn bare_key(&self, x: &str) -> String;
    /// The texts of many rows in one, with commas between them.
    fn joined(&self, one: &str, by: &str) -> String;

    // ---- rows ----

    /// The newest version of each row, as a table: `cols` of the row with the latest `by` for each `key`. What was unknown in that
    /// row is unknown, an older version does not fill it. `from`: the rows, with their condition; `after`: a condition on the newest version;
    /// `pack`: a name that none of these columns has.
    fn newest(&self, pack: &str, key: &str, cols: &[String], by: &str, from: &str, after: &str) -> String;
    /// The value of the row with the latest `by`, also if it is missing there.
    fn latest(&self, v: &str, by: &str) -> String;
    /// The value of the row with the smallest `by`.
    fn cheapest(&self, v: &str, by: &str) -> String;
    /// Joins to each row the newest one of `rows` that is not later: `on` are equations, `time` is the moment of the row, `at` that of the partner.
    fn as_of(&self, rows: &str, alias: &str, on: &[String], time: &str, at: &str) -> String;
    /// Whether that needs an equation in which this row has a column.
    fn as_of_needs_column(&self) -> bool;
    /// Are these values one of the rows of the table `keys`? With `nulls` a missing value is a value like any other, as in GROUP BY.
    fn among(&self, cols: &[String], keys: &str, nulls: bool) -> String;
    /// One number for the values of some columns: it is another one if one of them is.
    fn hash(&self, cols: &[String]) -> String;
    /// Do these columns hold other values than those? A missing one is a value like any other.
    fn other(&self, a: &[String], b: &[String]) -> String;
    /// Is it the same value? Two missing ones are.
    fn alike(&self, a: &str, b: &str) -> String;
    /// The value of the next row of a window or of the one before, nothing at its end.
    fn neighbour(&self, next: bool, x: &str, over: &str) -> String;
    /// So many different values are in a window; those that are missing do not count. `over` may be sorted: then it counts up to each row.
    fn different(&self, x: &str, over: &str) -> String;
    /// Sorted by it, a missing value comes last, up and down.
    fn sorted(&self, x: &str, down: bool) -> String;
    /// All columns but `cols`. `known`: those of them that the program speaks of, for a database that has to name them.
    fn all_but(&self, cols: &str, known: &[String]) -> String;
    /// Several values as one, to count the different ones.
    fn row(&self, parts: &str) -> String;
    fn count_if(&self, cond: &str) -> String;
    /// So many different keys.
    fn count_keys(&self, key: &str) -> String;
    /// A number whose type nobody knows goes through a union in which every other arm has none: how an arm carries it, or that it
    /// has none, and how the one that was carried is taken out again.
    fn carried(&self, v: Option<&str>) -> String;
    fn taken(&self, column: &str) -> String;
    /// The value at place `n` of these, counted from 0; `n` is an expression.
    fn nth(&self, values: &[String], n: &str) -> String;
    /// A value as text by what it says, not by how it is kept: 200.00 and the float 200 are one number, the texts `01` and `1` are two.
    fn by_value(&self, column: &str) -> String;

    // ---- what the database has ----

    /// `source`, `col` and `is_type` of the columns of these tables; `names` are texts, and there may be none.
    fn columns_of(&self, names: &str) -> String;
    /// `col` and `ty` of the columns of a table, some of them aside; all names are texts.
    fn columns_besides(&self, table: &str, named: &str) -> String;
    /// `col`, `vals__` (how many different values), `rows__`, `top__` (the most frequent ones, in words) of each column of `rows`.
    fn values_of_columns(&self, rows: &str) -> String;
    /// Is the type `ty` a word, a flag or a whole number, and no moment, amount or list?
    fn plain_type(&self, ty: &str) -> String;
    /// Is it a flag, or one of a list of words?
    fn flag_type(&self, ty: &str) -> String;
    /// `accountType` is `account_type`, `x` is the name of a column.
    fn snake_case(&self, x: &str) -> String;
    /// `name` and `type` of the columns that a relation has, without reading its rows.
    fn describe(&self, rows: &str) -> String;
    /// A question that fails with these words if there is a table of this name.
    fn stop_if_there(&self, name: &str, words: &str) -> String;
    /// `source` of those tables that throw old versions of a row away; nothing where none does.
    fn merging(&self, names: &str) -> Option<String>;
    /// A type of a day that ends before `day`: which one it is, and the question whether this column of a table has it.
    fn too_far(&self, day: &str, table: &str, column: &str) -> Option<(&'static str, String)>;

    // ---- tables ----

    /// The rows of a table as they are now, without the versions that it still has to throw away.
    fn stored(&self, table: &str) -> String;
    /// A relation under the name `t`.
    fn aliased(&self, from: &str) -> String;
    /// Some rows of a table that a text reads. `last`: the text asks for the newest version of each. If the table throws old ones away
    /// itself (`merges`), the condition is asked before it does so: a newer one may have arrived after the end of this run.
    fn some_rows(&self, table: &str, last: bool, merges: bool, cond: &str) -> String;
    /// Of the rows of this SELECT the first one for each `key`, sorted by `by`; `last`: the last one. All of them are columns that it gives.
    fn one_of_each(&self, select: &str, key: &str, by: &str, last: bool) -> String;
    /// A text of SQL as a table; it means what it means to its author. `mine`: it is written for this database; `session`: what
    /// the program says every session begins with.
    fn own_table(&self, text: &str, mine: bool, session: &str) -> String;
    /// The head of a statement that makes a table for this session only.
    fn temp(&self, name: &str) -> String;
    /// Makes the place in which tables of this name lie, if it has one.
    fn schema(&self, name: &str) -> String;
    /// To stand in a SELECT: an error with these words, if there is a row.
    fn stop(&self, words: &str) -> String;
    /// The name of what is written for a table that people read, if that is a view.
    fn house(&self, name: &str) -> Option<String>;

    // ---- how a table lies on the disk: `stored click"""..."""` ----

    /// Is there nothing in it that can make a number wrong? `thing`: these rows are read by other numbers.
    fn storage(&self, own: &Own, key: &[String], thing: Option<&str>) -> Checked<()>;
    /// The columns that it speaks of. `has`: is there a column of this name?
    fn storage_columns(&self, own: &Own, has: &dyn Fn(&str) -> bool) -> Vec<String>;
    /// `name`: what this column is called in the table; `key`: how the table is sorted if nobody says it. Nothing where nobody can choose.
    fn kept(&self, own: &Own, key: &[String], name: &dyn Fn(&str) -> Option<String>) -> Option<Kept>;
    /// The rows that may be gone already, as a condition.
    fn gone(&self, own: &Own) -> Option<String>;
    /// Makes such a table once, empty, and throws it away: whether the database takes it.
    fn try_kept(&self, k: &Kept, sql: &str) -> String;

    // ---- writing ----

    /// Makes the memory if there is none: a line for each source in `seen`, and for each table in `made`.
    fn make_memory(&self) -> String;
    /// Writes one line of `made`, outside of a run.
    fn note(&self, name: &str, text: &str, version: u64) -> String;
    /// All that a run asks and writes. If a question stops it, nothing is written: people read what they read before, and so does the next
    /// run. If it breaks off anywhere else, the next run must see either the state before or a memory that says `(run)` `started`.
    /// `v`: the version of this run.
    fn refresh(&self, acts: &[Act], v: u64) -> String;
    /// The rows of a table that a run has changed, for the questions behind that step: the table itself where `refresh` writes in the order
    /// of the steps, or what will be in it. `was`: its rows before this step, with the names that its columns have now; `w`: what is
    /// written, nothing if only names are others.
    fn touched(&self, table: &str, was: &str, w: Option<&Write>) -> String;
    /// The same for whoever runs the SQL themselves: if a question stops it, the tables that people read are those from before.
    fn deploy(&self, steps: &[Step]) -> String;
    /// The table `name` as it was before `deploy`, for the questions of that script: what has to be made first, and where its rows are.
    /// There may be no such table. `cols`: a column of `new`, and what the old table calls it.
    fn before(&self, name: &str, new: &str, temp: &str, cols: &[(String, String)]) -> (String, String);

    // ---- thousands of tiny databases ----

    /// A number below `n` that looks random, always the same one for these values.
    fn dice(&self, of: &str, salt: &str, n: usize) -> String;
    /// The numbers from 0 to below `n`, one in each row.
    fn numbers(&self, name: &str, n: usize) -> String;
    /// A temporary table with these rows, each of them of the database whose number stands before it; `now` is the day they live in.
    fn given(&self, name: &str, cells: &[Cell], rows: &[(usize, Vec<String>)], now: &str) -> String;
}

// ---- what several of them write in the same way ----

fn same_function(f: Fun, a: &[String]) -> String {
    format!("{}({})", f.name(), a.join(", "))
}

/// Half up, away from zero, also for floats.
fn round_half_up(x: &str, digits: Option<&String>, power: &str) -> String {
    let ten = digits.map_or("1".to_string(), |n| format!("{power}(10, {n})"));
    format!("(sign({x}) * floor(abs({x}) * {ten} + 0.5) / {ten})")
}

fn asof_join(rows: &str, alias: &str, on: &[String], time: &str, at: &str) -> String {
    let on: Vec<String> = on.iter().cloned().chain([format!("{time} >= {at}")]).collect();
    format!("\nASOF LEFT JOIN (\n{rows}\n) AS {alias} ON {}", on.join(" AND "))
}

fn among_present(cols: &[String], keys: &str) -> String {
    if cols.len() == 1 { format!("{} IN (SELECT * FROM {keys})", cols[0]) } else { format!("({}) IN (SELECT * FROM {keys})", cols.join(", ")) }
}

fn qualified(select: &str, key: &str, order: &str) -> String {
    format!("{select}\nQUALIFY row_number() OVER (PARTITION BY {key} ORDER BY {order}) = 1")
}

fn in_a_list(values: &[String], n: &str) -> String {
    format!("[{}][1 + {n}]", values.join(", "))
}

fn rows_with(table: &str, last: bool, merges: bool, cond: &str) -> String {
    format!("(SELECT * FROM {table}{} {} {cond})", if last { " FINAL" } else { "" }, if last && merges { "PREWHERE" } else { "WHERE" })
}

fn plus_interval(x: &str, n: u32, unit: &str) -> String {
    format!("{x} + INTERVAL {n} {unit}")
}

fn minus_interval(x: &str, n: u32, unit: &str) -> String {
    format!("{x} - INTERVAL {n} {unit}")
}

fn count_distinct(x: &str, over: &str) -> String {
    format!("count(DISTINCT {x}) OVER ({over})")
}

/// Both sort a missing value last by themselves, up and down.
fn missing_last(x: &str, down: bool) -> String {
    format!("{x}{}", if down { " DESC" } else { "" })
}

fn bool_or_enum(ty: &str) -> String {
    format!("{ty} LIKE '%Bool%' OR {ty} = 'BOOLEAN' OR lower({ty}) LIKE '%enum%'")
}

/// The names that types have in both of them.
fn family(bare: &str) -> Option<&'static str> {
    let bare = bare.to_lowercase();
    Some(match bare.as_str() {
        x if x.ends_with(']') || ["array(", "map(", "tuple(", "nested(", "struct(", "union(", "aggregatefunction(", "variant(", "dynamic", "json", "object(", "interval", "point", "ring", "polygon", "nothing"].iter().any(|w| x.starts_with(w)) => return None,
        x if x.starts_with("int") || x.starts_with("uint") || matches!(x, "tinyint" | "smallint" | "bigint" | "hugeint" | "utinyint" | "usmallint" | "uinteger" | "ubigint" | "uhugeint") => "int",
        x if x.starts_with("dec") => "decimal",
        x if x.starts_with("float") || matches!(x, "double" | "real") => "float",
        x if x.starts_with("bool") => "bool",
        x if x.starts_with("datetime") || x.starts_with("timestamp") => "time",
        x if x.starts_with("date") => "date",
        _ => "text",
    })
}

/// `CREATE SCHEMA IF NOT EXISTS mart;` for `mart.daily`
fn make_schema(what: &str, name: &str) -> String {
    let mut parts = crate::native::name_parts(name);
    parts.pop();
    if parts.is_empty() { String::new() } else { format!("CREATE {what} IF NOT EXISTS {};\n", parts.iter().map(|p| crate::sql::q(p)).collect::<Vec<_>>().join(".")) }
}

fn new_columns(table: &str, drop: &[String], rename: &[[String; 3]]) -> String {
    let q = crate::sql::q;
    let other = |a: &str, b: &str| format!("ALTER TABLE {table} RENAME COLUMN {} TO {};\n", q(a), q(b));
    let mut s: String = drop.iter().map(|c| format!("ALTER TABLE {table} DROP COLUMN {};\n", q(c))).collect();
    rename.iter().for_each(|[before, then, _]| s += &other(before, then));
    rename.iter().for_each(|[_, then, now]| s += &other(then, now));
    s
}

fn view(schema: String, name: &str, sql: &str, was_table: bool) -> String {
    let drop = if was_table { format!("DROP TABLE IF EXISTS {name};\n") } else { String::new() };
    format!("{schema}{drop}CREATE OR REPLACE VIEW {name} AS\n{sql};\n")
}

fn insert_note(name: &str, text: &str, version: u64) -> String {
    format!("INSERT INTO {HOUSE}.made VALUES ('{name}', {text}, {version});\n")
}

/// `more`: a last column.
fn insert_seen(ends: &[Seen], more: &str) -> String {
    if ends.is_empty() {
        return String::new();
    }
    format!("INSERT INTO {HOUSE}.seen VALUES {};\n", ends.iter().map(|e| format!("('{}', '{}', '{}', {}, {}, '{}', '{}'{more})", e.source, e.by, e.upto, e.before, e.at, e.since, e.print)).collect::<Vec<_>>().join(", "))
}
