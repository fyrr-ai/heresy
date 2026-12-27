//! What a program says, before anything is checked.

use crate::db::Db;
use crate::lex::Span;

#[derive(Clone, Debug)]
pub struct X {
    pub e: E,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum E {
    /// `amount`, `customer.country`
    Path(Vec<String>),
    Num(String),
    Text(String),
    Date(String),
    Bool(bool),
    Null,
    Not(Box<X>),
    Neg(Box<X>),
    Bin(&'static str, Box<X>, Box<X>),
    /// `a else b`: b where a is missing
    Else(Box<X>, Box<X>),
    Case(Vec<(X, X)>, Option<Box<X>>),
    /// `x = a`, `since 2026-11-01 x = b`: a, the day, b, and the time of the row that decides
    Until(Box<X>, String, Box<X>, Box<X>),
    In(Box<X>, Vec<X>, bool, Vec<String>),
    Between(Box<X>, Box<X>, Box<X>),
    IsNull(Box<X>, bool),
    Like(Box<X>, Box<X>, bool),
    Call(Box<Call>),
}

#[derive(Clone, Debug, Default)]
pub struct Call {
    pub name: String,
    pub args: Vec<X>,
    pub distinct: bool,
    /// `sum(x) where c`
    pub filter: Option<X>,
    /// `sum(x) at last day per product_id`
    pub at_last: Option<(X, Vec<X>)>,
    /// `avg(x) at every day`: a level, counted once for each day it was taken
    pub at_every: bool,
    /// `min(day) per customer_id by at`
    pub per: Option<(Vec<X>, Vec<(X, bool)>)>,
    /// `click"""a {x} b"""`: the engine's own text before, between and after the arguments
    pub text: Vec<String>,
    /// a function of the engine that makes one value of many rows
    pub many: bool,
    /// `click.quantile(0.9)(amount) [EUR]`: nobody but the author knows
    pub unit: Option<UnitText>,
    /// objects of this program that it speaks of: `click.dictGet('house.rates', 'rate', currency)`
    pub objects: Vec<String>,
}

/// `[EUR/currency]`: names above and below the line
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnitText {
    pub over: Vec<String>,
    pub under: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub ty: String,
    pub optional: bool,
    /// `or null` stands there: NULL breaks no promise
    pub null: bool,
    /// `or ''`: the source writes an empty text where it has no value
    pub blank: bool,
    pub unit: Option<UnitText>,
    /// `at day`: a level at a point in time, not a flow
    pub level_at: Option<String>,
    pub values: Option<Vec<String>>,
    /// `or other`: the list is what is known today
    pub open: bool,
    pub role: Role,
    pub means: Option<Means>,
    pub span: Span,
}

/// What a text with a list of values is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Plain,
    /// something that a thing goes through: every rule has to place all of its values
    State,
    /// a sort of things: a rule may name some of them
    Kind,
}

/// What it means that a value is missing.
#[derive(Clone, Debug)]
pub enum Means {
    /// it is read as this value
    Value(X),
    /// it exists and nobody has told us yet: numbers wait for it
    Unknown,
    /// there is no such thing: whoever uses it has to say `is not null`
    Nothing,
}

/// A part of a text that an engine reads.
#[derive(Clone, Debug)]
pub enum Piece {
    Text(String),
    /// the name of a source, wherever it stands
    Source(Told),
    /// `raw.orders.id`: a column with the whole name of its table; the short form, once the rows stand in the place of the table
    Column { written: String, short: String },
    /// `{order}`, before anybody knows what it is
    Name(String, Span),
    /// `{revenue by day}`: the rows of a question
    Rows(Question),
    /// `{now}`: the time of the run, the same one for everything that it makes
    Now,
}

/// A source in a text of SQL.
#[derive(Clone, Debug)]
pub struct Told {
    pub name: String,
    /// `raw.orders as o final`
    pub written: String,
    /// ` AS o`, for the rows that stand in its place
    pub alias: String,
    /// with FINAL
    pub last: bool,
    /// it can only stay as it is written: then the run sees whatever is there
    pub fixed: bool,
}

/// A text of one engine, or of every one (`sql`).
#[derive(Clone, Debug)]
pub struct Own {
    pub engine: String,
    pub pieces: Vec<Piece>,
    /// tables and functions that nobody has described: what they say now, nobody knows
    pub unknown: Vec<String>,
    /// objects of this program that it speaks of
    pub objects: Vec<String>,
    pub span: Span,
}

impl Own {
    pub fn sources(&self) -> std::collections::BTreeSet<&String> {
        self.pieces.iter().filter_map(|p| if let Piece::Source(t) = p { Some(&t.name) } else { None }).collect()
    }
    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.pieces.iter().filter_map(|p| if let Piece::Rows(q) = p { Some(q) } else { None })
    }
    /// Everything between the holes, as one text.
    pub fn text(&self) -> String {
        let part = |p: &Piece| match p {
            Piece::Text(t) => t.clone(),
            Piece::Source(t) => t.written.clone(),
            Piece::Column { written, .. } => written.clone(),
            Piece::Name(n, _) => n.clone(),
            Piece::Rows(_) => "(rows__)".into(),
            Piece::Now => "(now__)".into(),
        };
        self.pieces.iter().map(part).collect()
    }
    pub fn backslash(&self) -> bool {
        crate::db::backslash(&self.engine)
    }
    /// The database that reads it; a text for all of them is read like one for the first.
    pub fn db(&self) -> Db {
        crate::db::named(&self.engine).unwrap_or(crate::db::ALL[0])
    }
    pub fn reads_now(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Now))
    }
    /// A function that can say something else tomorrow without any new row.
    pub fn moody(&self) -> Option<String> {
        crate::native::moody_in(&self.engine, &self.text(), &self.objects)
    }
    /// A source whose rows cannot be put in its place.
    pub fn fixed(&self) -> Option<&String> {
        self.pieces.iter().find_map(|p| if let Piece::Source(t) = p { Some(&t.name).filter(|_| t.fixed) } else { None })
    }
}

/// `follows raw.orders by day(at) as day`: what a new row there can change here.
#[derive(Clone, Debug)]
pub struct Follow {
    pub input: String,
    pub by: Vec<Named>,
    pub span: Span,
}

/// Something that only the engine knows: a dictionary, a view of its own, a function.
#[derive(Clone, Debug)]
pub struct Object {
    pub name: String,
    pub own: Own,
    /// again after every change of what it reads
    pub then: Option<Own>,
    /// `follows raw.rates`: what it reads, where its text does not name it
    pub follows: Vec<(String, Span)>,
    /// sources, tables and other objects that it reads, by name; found out once the whole program is read
    pub reads: Vec<String>,
    /// `follows nothing`
    pub alone: bool,
    /// it reads a table of this program, itself or through another object: it is made after them
    pub late: bool,
    pub span: Span,
}

impl Object {
    /// The words with which its text begins, without the blanks between them.
    pub fn first_words(&self) -> String {
        self.own.text().split_whitespace().take(12).collect::<Vec<_>>().join(" ").to_uppercase()
    }
    /// Its text changes nothing where it is there already.
    pub fn stays(&self) -> bool {
        self.first_words().contains("IF NOT EXISTS")
    }
    /// It holds rows of its own, taken from others when it was made: only somebody who makes it again brings new ones.
    pub fn copies(&self) -> bool {
        let words = self.first_words();
        let first = |w: &str| words.split(' ').skip_while(|x| matches!(*x, "CREATE" | "OR" | "REPLACE" | "TEMPORARY" | "TEMP" | "PERSISTENT")).next() == Some(w);
        let all = self.own.text().split_whitespace().collect::<String>().to_uppercase();
        first("TABLE") && (all.contains("SELECT") || crate::db::named(&self.own.engine).is_some_and(|d| d.about().tables_are_copies)) || first("DICTIONARY") && (!all.contains("LIFETIME(") || all.contains("LIFETIME(0)") || all.contains("LIFETIME(MIN0MAX0)"))
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub columns: Vec<Column>,
    pub arrives: Option<String>,
    pub key: Vec<String>,
    /// `ignores deleted, test because '...'`: columns that are there and that this program does not ask
    pub ignores: Vec<(String, Span)>,
    /// the engine throws old versions of a row away when it likes (found out at a refresh)
    pub merges: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Copy, PartialOrd, Ord)]
pub enum Absent {
    /// checked: every row must find its partner
    Never,
    /// `or missing`: the author must say what happens
    Missing,
    /// `or skip`: without the partner the row does not count
    Skip,
    /// `or wait`: the row stays out of numbers that need the partner, and is counted
    Wait,
    /// nobody said it: `max(payment.paid_on)` over no payment, `previous(day)` of the first one
    Empty,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub name: String,
    pub to: String,
    pub on: Vec<X>,
    pub absent: Absent,
    /// `belongs to`: a part counts only where its whole counts
    pub whole: bool,
    /// `as of x`: the newest partner not later than x
    pub as_of: Option<X>,
    /// `up to 3 days`; nothing inside: `however old`
    pub oldest: Option<Option<u32>>,
    /// `or wait up to 10 days`
    pub patience: Option<u32>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Attr {
    pub name: String,
    /// `tags click.Array(String) = ...`: a type that nobody could know
    pub ty: Option<String>,
    pub expr: X,
    pub unit: Option<UnitText>,
    /// the first day of the newest `since` rule; empty for a rule that has only an end
    pub dated: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum From {
    /// source name, `latest by`
    Source { name: String, latest: Option<String>, only: Option<X> },
    /// one row per pair: of two entities, or of an entity and the days of a span
    Pair { a: String, b: String, only: X },
    /// the engine's own text with a promised shape
    Sql { own: Own, columns: Vec<Column>, follows: Vec<Follow> },
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub name: String,
    pub key: Vec<String>,
    pub from: From,
    pub time: Option<String>,
    /// all rules together: a row counts when every one of them holds
    pub counts: Option<X>,
    /// `counts when ...`, one by one as they were written
    pub rules: Vec<X>,
    pub links: Vec<Link>,
    pub attrs: Vec<Attr>,
    /// what must be true for every row, with the words for whoever reads the alarm
    pub requires: Vec<(X, Option<String>)>,
    /// how its rows lie on the disk
    pub stored: Option<Own>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Measure {
    pub name: String,
    pub entity: String,
    pub ty: Option<String>,
    pub expr: X,
    /// `measure revenue [EUR] = ...`: a promise that is checked
    pub unit: Option<UnitText>,
    /// the last day behind a number, for a rule that waits some days. Nobody wrote it, so nobody reads about it
    pub made: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Named {
    pub expr: X,
    pub name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Question {
    pub items: Vec<Named>,
    pub by: Vec<Named>,
    /// `of each order`: one row per order, not a sum over many
    pub each: Option<String>,
    pub only: Option<X>,
    pub having: Option<X>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Copy)]
pub enum Kind {
    Table,
    Panel,
    Alert,
    Export,
}

#[derive(Clone, Debug)]
pub struct Output {
    pub kind: Kind,
    pub name: String,
    pub question: Question,
    /// how its rows lie on the disk
    pub stored: Option<Own>,
    /// `closes after 5 days moves up to 0.5 %`
    pub closes: Option<Closes>,
    pub span: Span,
}

/// When a month is over for good: so many days after its last one, and how far its numbers may still move.
#[derive(Clone, Debug, PartialEq)]
pub struct Closes {
    pub after: u32,
    /// in percent
    pub moves: String,
}

/// `require revenue = paid by month within 0.5 % after 5 days 'finance counts the same money'`
#[derive(Clone, Debug)]
pub struct Claim {
    /// both sides, then the last day behind each of them
    pub question: Question,
    pub op: &'static str,
    /// how far apart they may be, and whether that is in percent
    pub within: Option<(String, bool)>,
    /// so many days after its last row a group must be right
    pub after: u32,
    pub words: Option<String>,
    pub span: Span,
}

/// Why a definition says what it says, and what else the request could have meant: `because 'finance reports paid orders only'`,
/// `not 'orders in transit'`. Nobody checks the words; they come back wherever the definition is refused, changed or read.
#[derive(Clone, Debug)]
pub struct Reason {
    pub because: Option<String>,
    pub not: Vec<String>,
    /// the whole definition that it stands behind
    pub span: Span,
}

/// Rows of sources, and what the outputs say about them.
#[derive(Clone, Debug)]
pub struct Example {
    pub title: String,
    pub span: Span,
    pub given: Vec<(String, Vec<(String, X)>)>,
    /// no row: `nothing`
    pub then: Vec<(String, Option<Vec<(String, X)>>)>,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub zone: Option<String>,
    pub zone_span: Span,
    pub sources: Vec<Source>,
    pub entities: Vec<Entity>,
    pub measures: Vec<Measure>,
    pub outputs: Vec<Output>,
    /// what must be true of numbers over many rows
    pub claims: Vec<Claim>,
    pub examples: Vec<Example>,
    pub reasons: Vec<Reason>,
    pub objects: Vec<Object>,
    /// what every session of an engine begins with: its settings, functions of one's own
    pub sessions: Vec<Own>,
    /// a source with one row and one column that holds the present time
    pub clock: Option<(String, String)>,
    /// an older program: nothing is asked about what it leaves unsaid
    pub lenient: bool,
    /// nobody asks for reasons (tests of everything else)
    pub unsaid: bool,
    /// without such a source: the time this run was started with, `2026-12-24 08:00:00`
    pub now: String,
}

/// In a rule with two sides: every value that nobody has listed, `not ('Bank', other)`.
pub const OTHER: &str = "\u{0}other";

impl Measure {
    pub fn said(&self) -> bool {
        !self.made
    }
}

impl Claim {
    /// `revenue = paid by month`
    pub fn text(&self) -> String {
        // `complete` was put around it by the compiler
        let side = |i: usize| match &self.question.items[i].expr.e {
            E::Call(c) if c.name == "complete" => crate::show::show(&c.args[0]),
            _ => crate::show::show(&self.question.items[i].expr),
        };
        let by = self.question.by.iter().map(|d| crate::show::show(&d.expr)).collect::<Vec<_>>().join(", ");
        format!("{} {} {}{}{by}", side(0), self.op, side(1), if by.is_empty() { "" } else { " by " })
    }
}

impl Output {
    /// Written by a refresh; the others are asked when somebody looks.
    pub fn stored(&self) -> bool {
        matches!(self.kind, Kind::Table | Kind::Export)
    }
}

impl Reason {
    pub fn text(&self) -> String {
        self.because.iter().map(|b| format!("because '{b}'")).chain(self.not.iter().map(|n| format!("not '{n}'"))).collect::<Vec<_>>().join(", ")
    }
}

impl Question {
    pub fn expressions(&mut self) -> Vec<&mut X> {
        self.items.iter_mut().chain(&mut self.by).map(|i| &mut i.expr).chain(&mut self.only).chain(&mut self.having).collect()
    }
}

impl Entity {
    /// Everything that its own rows are asked.
    pub fn expressions(&mut self) -> Vec<&mut X> {
        let mut out = vec![];
        match &mut self.from {
            From::Source { only: Some(x), .. } | From::Pair { only: x, .. } => out.push(x),
            From::Sql { own, .. } => out.extend(own.pieces.iter_mut().filter_map(|p| if let Piece::Rows(q) = p { Some(q) } else { None }).flat_map(Question::expressions)),
            From::Source { .. } => (),
        }
        out.extend(self.attrs.iter_mut().map(|a| &mut a.expr).chain(&mut self.counts).chain(&mut self.rules).chain(self.requires.iter_mut().map(|r| &mut r.0)));
        out.extend(self.links.iter_mut().flat_map(|l| l.on.iter_mut().chain(&mut l.as_of)));
        out
    }
}

impl Program {
    /// Why the definition in which this stands says what it says.
    pub fn reason(&self, s: Span) -> Option<&Reason> {
        self.reasons.iter().find(|r| r.span.file == s.file && r.span.start <= s.start && s.end <= r.span.end)
    }
    pub fn entity(&self, name: &str) -> Option<&Entity> {
        self.entities.iter().find(|e| e.name == name)
    }
    pub fn source(&self, name: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.name == name)
    }
    pub fn measure(&self, name: &str) -> Option<&Measure> {
        self.measures.iter().find(|m| m.name == name)
    }
    /// Every expression in it.
    pub fn expressions(&mut self) -> Vec<&mut X> {
        let mut out: Vec<&mut X> = self.measures.iter_mut().map(|m| &mut m.expr).collect();
        out.extend(self.entities.iter_mut().flat_map(Entity::expressions));
        out.extend(self.outputs.iter_mut().map(|o| &mut o.question).chain(self.claims.iter_mut().map(|c| &mut c.question)).flat_map(Question::expressions));
        out
    }
    pub fn object(&self, name: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.name == name)
    }
    /// The sources that these objects are made of; nothing if nobody said it of one of them.
    pub fn behind_objects(&self, names: &[String]) -> Option<std::collections::BTreeSet<String>> {
        let mut out = std::collections::BTreeSet::new();
        for o in names.iter().filter_map(|n| self.object(n)) {
            if o.reads.is_empty() && !o.alone {
                return None;
            }
            out.extend(o.reads.iter().filter(|r| self.source(r).is_some()).cloned());
            out.extend(self.behind_objects(&o.reads.iter().filter(|r| self.object(r).is_some()).cloned().collect::<Vec<_>>())?);
        }
        Some(out)
    }
    /// What every session of this engine begins with.
    pub fn session(&self, engine: &str) -> String {
        self.sessions.iter().filter(|s| s.engine == engine).map(|s| format!("{};\n", s.text().trim().trim_end_matches(';'))).collect()
    }

    /// `click.domain(url)`: what is written for one engine only, with the word in front of it.
    pub fn engine_calls(&self) -> Vec<(Span, &str)> {
        fn walk<'x>(x: &'x X, out: &mut Vec<(Span, &'x str)>) {
            if let E::Call(c) = &x.e
                && let Some((engine, _)) = c.name.split_once('.')
            {
                out.push((x.span, engine));
            }
            x.parts().into_iter().for_each(|p| walk(p, out));
        }
        fn types<'x>(span: Span, ty: &'x str) -> Option<(Span, &'x str)> {
            ty.split_once('.').map(|t| (span, t.0))
        }
        let mut out: Vec<(Span, &str)> = self.sources.iter().flat_map(|s| &s.columns).filter_map(|c| types(c.span, &c.ty)).collect();
        out.extend(self.measures.iter().filter_map(|m| types(m.span, m.ty.as_ref()?)));
        for e in &self.entities {
            out.extend(e.attrs.iter().filter_map(|a| types(a.span, a.ty.as_ref()?)));
            match &e.from {
                From::Source { only: Some(x), .. } | From::Pair { only: x, .. } => walk(x, &mut out),
                From::Sql { own, columns, .. } => {
                    out.extend(Some((own.span, own.engine.as_str())).filter(|o| o.1 != "sql"));
                    out.extend(columns.iter().filter_map(|c| types(c.span, &c.ty)));
                }
                _ => (),
            }
            let links = e.links.iter().flat_map(|l| l.on.iter().chain(&l.as_of));
            e.attrs.iter().map(|a| &a.expr).chain(&e.counts).chain(e.requires.iter().map(|r| &r.0)).chain(links).for_each(|x| walk(x, &mut out));
        }
        self.measures.iter().for_each(|m| walk(&m.expr, &mut out));
        for q in self.outputs.iter().map(|o| &o.question).chain(self.claims.iter().map(|c| &c.question)) {
            q.items.iter().chain(&q.by).map(|i| &i.expr).chain(&q.only).chain(&q.having).for_each(|x| walk(x, &mut out));
        }
        out
    }
}

impl Entity {
    /// One more rule. A later one never takes an earlier one away.
    pub fn rule(&mut self, x: X) {
        self.rules.push(x.clone());
        self.counts = Some(match self.counts.take() {
            Some(old) => X { span: x.span, e: E::Bin("and", Box::new(old), Box::new(x)) },
            None => x,
        });
    }
    pub fn link(&self, name: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.name == name)
    }
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name == name)
    }
}

impl Call {
    /// One value from many rows: `sum`, `count`, and what an engine says of its own functions.
    pub fn gathers(&self) -> bool {
        self.many || matches!(self.name.as_str(), "sum" | "count" | "min" | "max" | "avg" | "first" | "last")
    }

    /// `click.quantile(0.9)`: the engine, and what it calls the function.
    pub fn native(&self) -> Option<(&str, &str)> {
        self.name.split_once('.')
    }

    /// It can give another value tomorrow without any new row.
    pub fn moody(&self) -> bool {
        self.native().is_some_and(|(engine, name)| if self.text.is_empty() { crate::native::moody(engine, name) && !(crate::native::of_object(name) && self.objects.iter().any(|o| matches!(self.args.first().map(|a| &a.e), Some(E::Text(t)) if t == o))) } else { crate::native::moody_in(engine, &self.text.join("x"), &self.objects).is_some() })
    }

    /// Asked of whole groups, not of rows: `revenue per month`, `rank(revenue) per month`, `previous(revenue)`.
    pub fn of_groups(&self) -> bool {
        match self.name.as_str() {
            "total" | "rank" | "running" => self.per.is_some(),
            "previous" | "trailing" => self.per.is_none(),
            _ => false,
        }
    }
}

impl X {
    pub fn asks_groups(&self) -> bool {
        matches!(&self.e, E::Call(c) if c.of_groups()) || self.parts().into_iter().any(X::asks_groups)
    }
    pub fn moody(&self) -> bool {
        matches!(&self.e, E::Call(c) if c.moody() || !c.objects.is_empty()) || self.parts().into_iter().any(X::moody)
    }
    /// Does it need a row at all? `-1` does not.
    pub fn of_rows(&self) -> bool {
        matches!(&self.e, E::Path(_)) || matches!(&self.e, E::Call(c) if c.args.is_empty()) || self.parts().into_iter().any(X::of_rows)
    }
    pub fn path(names: &[&str], span: Span) -> X {
        X { e: E::Path(names.iter().map(|s| s.to_string()).collect()), span }
    }
    /// Every direct part of an expression.
    pub fn parts_mut(&mut self) -> Vec<&mut X> {
        match &mut self.e {
            E::Path(_) | E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::Null => vec![],
            E::Not(a) | E::Neg(a) | E::IsNull(a, _) => vec![a],
            E::Bin(_, a, b) | E::Else(a, b) | E::Like(a, b, _) => vec![a, b],
            E::Until(a, _, b, t) => vec![a, b, t],
            E::Between(a, b, c) => vec![a, b, c],
            E::In(a, list, ..) => std::iter::once(&mut **a).chain(list).collect(),
            E::Case(whens, other) => whens.iter_mut().flat_map(|(c, v)| [c, v]).chain(other.as_deref_mut()).collect(),
            E::Call(c) => {
                let c = &mut **c;
                let mut v: Vec<&mut X> = c.args.iter_mut().chain(&mut c.filter).collect();
                if let Some((x, per)) = &mut c.at_last {
                    v.push(x);
                    v.extend(per);
                }
                if let Some((per, by)) = &mut c.per {
                    v.extend(per);
                    v.extend(by.iter_mut().map(|(x, _)| x));
                }
                v
            }
        }
    }
    pub fn parts(&self) -> Vec<&X> {
        match &self.e {
            E::Path(_) | E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_) | E::Null => vec![],
            E::Not(a) | E::Neg(a) | E::IsNull(a, _) => vec![a],
            E::Bin(_, a, b) | E::Else(a, b) | E::Like(a, b, _) => vec![a, b],
            E::Until(a, _, b, t) => vec![a, b, t],
            E::Between(a, b, c) => vec![a, b, c],
            E::In(a, list, ..) => std::iter::once(&**a).chain(list).collect(),
            E::Case(whens, other) => whens.iter().flat_map(|(c, v)| [c, v]).chain(other.as_deref()).collect(),
            E::Call(c) => {
                let mut v: Vec<&X> = c.args.iter().chain(&c.filter).collect();
                if let Some((x, per)) = &c.at_last {
                    v.push(x);
                    v.extend(per);
                }
                if let Some((per, by)) = &c.per {
                    v.extend(per);
                    v.extend(by.iter().map(|(x, _)| x));
                }
                v
            }
        }
    }
}
