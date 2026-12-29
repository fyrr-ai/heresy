//! Writes a query of ClickHouse down again for DuckDB, so that it gives the same rows. It follows the types, because in ClickHouse much hangs on
//! them: a column that is not `Nullable` has a zero or an empty text where other engines have NULL. What has no exact counterpart is refused.
use super::kinds::*;
use super::parse::*;
use crate::engine::Res;
use crate::sql::{quote, text};
use std::rc::Rc;

pub type Columns = Vec<(String, Type)>;

/// A table that a query can read, by the name that DuckDB has for it.
pub struct Relation {
    pub name: Vec<String>,
    pub columns: Columns,
    pub last: Option<Last>,
    pub outside: bool, // a source that says in which database it is, as if ClickHouse had them
}

/// What `final` leaves of the rows with the same key: the one with the largest version, unless that says that it is deleted.
#[derive(Clone, Default, Debug)]
pub struct Last {
    pub key: Vec<Expr>,
    pub version: Option<String>,
    pub deleted: Option<String>,
}

// how strongly DuckDB's operators bind
pub const OR: u8 = 1;
pub const AND: u8 = 2;
pub const NOT: u8 = 3;
pub const IS: u8 = 4;
pub const COMPARE: u8 = 5;
pub const IN: u8 = 6;
pub const OTHER: u8 = 7;
pub const PLUS: u8 = 8;
pub const TIMES: u8 = 9;
pub const MINUS: u8 = 10;
pub const CAST: u8 = 11;
pub const ATOM: u8 = 12;

/// An expression in DuckDB's SQL, with the type that it has in ClickHouse.
#[derive(Clone, Debug)]
pub struct Piece {
    pub sql: String,
    pub of: Type,
    pub bind: u8,
    pub fixed: Option<String>, // the value of a text or a number that is written down
    pub inside: Vec<Piece>,    // the parts of a tuple or an array that is written down, and the number of an interval
}

impl Piece {
    pub fn new(sql: impl Into<String>, of: impl Into<Type>) -> Piece {
        Piece::bound(sql, of, ATOM)
    }

    pub fn bound(sql: impl Into<String>, of: impl Into<Type>, bind: u8) -> Piece {
        Piece { sql: sql.into(), of: of.into(), bind, fixed: None, inside: vec![] }
    }

    /// The text for a place where nothing weaker than this can stand without brackets.
    pub fn at(&self, least: u8) -> String {
        if self.bind < least { format!("({})", self.sql) } else { self.sql.clone() }
    }

    pub fn or_null(mut self, null: bool) -> Piece {
        self.of = self.of.or_null(null);
        self
    }

    /// A whole number that has so many bits in DuckDB.
    pub fn room(mut self, bits: u16) -> Piece {
        self.of.room = bits;
        self
    }

    pub fn nan(mut self, nan: bool) -> Piece {
        self.of.nan = nan;
        self
    }

    pub fn cast(&self, to: &str, of: impl Into<Type>) -> Piece {
        Piece::bound(format!("{}::{to}", self.at(CAST)), of, CAST)
    }

    /// The value in SQL where NULL, which no other engine has there, is what ClickHouse writes for a missing value.
    pub fn filled(self) -> Res<Piece> {
        let of = Type { null: false, ..self.of };
        let blank = of.blank().map_err(|what| missing(&format!("the type {what}")))?;
        Ok(Piece::new(format!("coalesce({}, {blank})", self.sql), of))
    }
}

/// A table of a `from`, by its name in the query.
#[derive(Default)]
struct Place {
    name: String,
    columns: Columns,
    optional: bool,                  // a join can leave it without a row
    elements: bool,                  // the elements of an array, which go before columns with the same name
    elsewhere: Vec<(String, Piece)>, // what stands for a column: after `array join tags`, `tags` is one of the tags
}

/// The column that a name means: its table, its place in there, whether the name says the table, and how much of the name it takes.
struct Found {
    place: usize,
    column: usize,
    table: bool,
    end: usize,
}

struct Alias {
    name: String,
    of: Rc<Expr>,
    item: usize, // which one of the `select` it names, or a large number
}

/// Where in a `select` an expression stands: a name that the `select` gives is not known everywhere.
#[derive(Clone, Copy, PartialEq, Default)]
enum Spot {
    Item(usize),
    Order,
    Clause,
    #[default]
    Nowhere,
}

#[derive(Default)]
struct Scope {
    places: Vec<Place>,
    shared: Vec<(String, Piece)>, // the columns of `using`
    aliases: Vec<Alias>,
    spot: Spot,
    whole: bool,                   // it gives one row for all of its table, even if that is empty
    joined: Vec<(String, String)>, // what `arrayJoin` puts beside the tables: the array, and the name of its elements
    keys: Vec<Piece>,              // of `grouping sets`: what is missing in some of the rows
    windows: Vec<(String, Window)>,
}

pub struct Writer<'a> {
    pub find: &'a dyn Fn(&[String]) -> Option<&'a Relation>,
    pub nulls: bool, // `join_use_nulls`
    tables: Vec<(String, Columns)>,
    values: Vec<(String, Rc<Expr>, usize)>, // `with a + 1 as x`, and how many scopes there are in the `select` that it belongs to
    scopes: Vec<Scope>,
    pub lambdas: Vec<(String, Piece)>,
    busy: Vec<(usize, String)>, // the aliases that are being written out
}

/// A name as DuckDB takes it: in quotes only if it has to be.
pub fn ident(name: &str) -> String {
    const WORDS: &str = " all analyse analyze and anti any array as asc asof asymmetric at authorization between bigint binary bit boolean both by case \
        cast char character check coalesce collate collation column columns concurrently constraint create cross dec decimal default deferrable desc \
        describe distinct do else end except exclude exists extract false fetch filter float for foreign freeze from full generated glob group grouping \
        grouping_id groups having ilike in initially inner inout int integer intersect interval into is isnull join lambda lateral leading left like \
        limit map materialized national natural nchar none not notnull null nullif numeric offset on only or order out outer over overlaps overlay \
        partition pivot pivot_longer pivot_wider placing position positional precision primary qualify range real recursive references replace returning \
        right row rows sample select semi set setof show similar smallint some struct substring summarize symmetric table tablesample then time \
        timestamp to trailing treat trim true try_cast tuple union unique unpack unpivot using values varchar variadic verbose when where window with \
        within xmlattributes xmlconcat xmlelement xmlexists xmlforest xmlnamespaces xmlparse xmlpi xmlroot xmlserialize xmltable ";
    let plain = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !WORDS.contains(&format!(" {} ", name.to_ascii_lowercase()));
    if plain { name.to_string() } else { quote(name) }
}

/// Every name that is given in an expression, but not those in a query inside it.
fn aliases(expr: &Expr, item: usize, into: &mut Vec<Alias>) {
    let mut each = |list: &[&Expr]| list.iter().for_each(|e| aliases(e, usize::MAX, into));
    match expr {
        Expr::Named(of, name) => {
            each(&[of]);
            if !into.iter().any(|a| a.name == *name) {
                into.push(Alias { name: name.clone(), of: Rc::new((**of).clone()), item });
            }
        }
        Expr::Call(c) => {
            each(&c.args.iter().chain(&c.filter).chain(&c.knobs).collect::<Vec<_>>());
            if let Some(w) = &c.over {
                each(&w.by.iter().chain(w.order.iter().map(|o| &o.by)).collect::<Vec<_>>());
            }
        }
        Expr::Case { of, when, other } => {
            let of = of.iter().chain(other).map(Box::as_ref);
            each(&of.chain(when.iter().flat_map(|(a, b)| [a, b])).collect::<Vec<_>>());
        }
        Expr::Cast(of, _) | Expr::Interval(of, _) => each(&[of]),
        _ => {}
    }
}

impl<'a> Writer<'a> {
    pub fn new(find: &'a dyn Fn(&[String]) -> Option<&'a Relation>, nulls: bool) -> Writer<'a> {
        Writer { find, nulls, tables: vec![], values: vec![], scopes: vec![], lambdas: vec![], busy: vec![] }
    }

    /// A name for something that has none. The same expression gets the same names wherever it is written out again.
    fn fresh(&self, what: &str) -> String {
        let here = self.scopes.last().map_or(0, |s| s.places.len() + s.joined.len());
        format!("_sin_{what}{}_{here}", self.scopes.len())
    }

    /// A whole query, and its columns. At the top, a condition becomes the number that ClickHouse has for it.
    pub fn query(&mut self, query: &Query, top: bool) -> Res<(String, Columns)> {
        let before = (self.tables.len(), self.values.len(), self.nulls);
        for (name, value) in &query.settings {
            if name.eq_ignore_ascii_case("join_use_nulls") {
                self.nulls = value != "0" && !value.eq_ignore_ascii_case("false");
            }
        }
        let done = self.parts(query, top);
        self.tables.truncate(before.0);
        self.values.truncate(before.1);
        self.nulls = before.2;
        done
    }

    fn parts(&mut self, query: &Query, top: bool) -> Res<(String, Columns)> {
        let mut with = vec![];
        for one in &query.with {
            match one {
                With::Value(name, value) => self.values.push((name.clone(), Rc::new(value.clone()), self.scopes.len() + 1)),
                With::Table(name, columns, query) => {
                    let (sql, mut found) = self.query(query, false)?;
                    let mut head = ident(name);
                    if !columns.is_empty() {
                        found.iter_mut().zip(columns).for_each(|(c, name)| c.0 = name.clone());
                        head += &format!(" ({})", columns.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", "));
                    }
                    twins(&found)?;
                    with.push(format!("{head} as ({sql})"));
                    self.tables.push((name.clone(), found));
                }
            }
        }
        let several = query.parts.len() > 1;
        let (mut sql, mut columns) = (String::new(), Columns::new());
        for (i, (set, part)) in query.parts.iter().enumerate() {
            let (one, found, plain) = match part {
                Part::Select(select) => {
                    let (one, found) = self.select(select, top || several)?;
                    let plain = select.order.is_empty()
                        && select.order_all.is_none()
                        && select.limit.is_none()
                        && select.offset.is_none();
                    (one, found, plain)
                }
                Part::Query(query) => {
                    let (one, found) = self.query(query, top || several)?;
                    (one, found, false)
                }
            };
            if i == 0 {
                columns = found;
            } else {
                if columns.len() != found.len() {
                    return Err("sin counts other columns in the two parts of a `union` than ClickHouse".into());
                }
                for (one, more) in columns.iter_mut().zip(&found) {
                    one.1 = one.1.both(&more.1).ok_or_else(|| mixed(&one.1, &more.1))?;
                }
                sql += match set.as_str() {
                    "union all" => "\nunion all\n",
                    "union distinct" => "\nunion\n",
                    "except distinct" => "\nexcept\n",
                    "intersect distinct" => "\nintersect\n",
                    other => return Err(missing(&format!("`{other}`"))),
                };
            }
            // ClickHouse sorts and cuts only the last part, and DuckDB all of them together
            sql += &if several && !plain { format!("({one})") } else { one };
        }
        let head = if with.is_empty() { String::new() } else { format!("with {}\n", with.join(",\n")) };
        Ok((head + &sql, columns))
    }

    fn select(&mut self, select: &Select, numbers: bool) -> Res<(String, Columns)> {
        self.scopes.push(Scope { windows: select.windows.clone(), ..Scope::default() });
        let lambdas = std::mem::take(&mut self.lambdas);
        let done = self.selected(select, numbers);
        self.lambdas = lambdas;
        self.scopes.pop();
        done
    }

    fn scope(&mut self) -> &mut Scope {
        self.scopes.last_mut().unwrap()
    }

    fn selected(&mut self, select: &Select, numbers: bool) -> Res<(String, Columns)> {
        // the names that it gives are known in its joins as well
        let mut given = vec![];
        for (i, item) in select.items.iter().enumerate() {
            aliases(item, i, &mut given);
        }
        let others = select.filters.iter().chain(&select.group).chain(&select.having).chain(&select.qualify);
        others.chain(select.order.iter().map(|o| &o.by)).chain(&select.once).for_each(|e| aliases(e, usize::MAX, &mut given));
        self.scope().aliases = given;
        let mut from = String::new();
        for join in &select.from {
            from += &self.join(join)?;
        }
        // a star is written out, because a join gives its columns other names in DuckDB
        let mut items: Vec<(Expr, String)> = vec![];
        for item in &select.items {
            match item {
                Expr::Star(table, like, changes) => items.extend(self.star(table, like.as_deref(), changes)?),
                item => items.push((item.clone(), self.label(item))),
            }
        }
        // where the items stand now
        let mut given = std::mem::take(&mut self.scope().aliases);
        for alias in &mut given {
            let place = |(item, _): &(Expr, String)| matches!(item, Expr::Named(_, name) if *name == alias.name);
            alias.item = if alias.item == usize::MAX { usize::MAX } else { items.iter().position(place).unwrap_or(usize::MAX) };
        }
        self.scope().aliases = given;

        let grouped = !select.group.is_empty() || select.group_all;
        let folds = |e: &Expr| super::calls::folds(e);
        let asks =
            items.iter().map(|i| &i.0).chain(&select.having).chain(&select.qualify).chain(select.order.iter().map(|o| &o.by));
        self.scope().whole = !grouped && asks.into_iter().any(folds);
        // `group by 1` means the first item
        let place = |e: &Expr| match e {
            Expr::Number(n) => {
                n.parse::<usize>().ok().and_then(|n| Some(items.get(n.checked_sub(1)?)?.0.clone())).unwrap_or(e.clone())
            }
            other => other.clone(),
        };
        let group: Vec<Expr> = select.group.iter().map(&place).collect();
        let mut keys = vec![];
        self.scope().spot = Spot::Clause;
        for key in group.iter().filter(|key| !matches!(key, Expr::Call(c) if c.name == "tuple" && c.args.is_empty())) {
            // `group by (a, b)` groups by both
            match key {
                Expr::Call(c) if c.name == "tuple" => c.args.iter().try_for_each(|e| self.expr(e).map(|key| keys.push(key)))?,
                Expr::Text(_) | Expr::Number(_) | Expr::Null | Expr::Flag(_) => {}
                key => keys.push(self.expr(key)?),
            }
        }
        let mut sets = vec![];
        for set in &select.sets {
            let set = set.iter().map(|key| Ok(self.expr(&place(key))?.sql)).collect::<Res<Vec<_>>>()?;
            sets.push(format!("({})", set.join(", ")));
        }
        if !sets.is_empty() {
            self.scope().keys = keys.clone();
        }

        let (mut list, mut columns) = (vec![], Columns::new());
        for (i, (item, name)) in items.iter().enumerate() {
            self.scope().spot = Spot::Item(i);
            let mut piece = self.expr(item)?;
            if numbers && piece.of.kind == Kind::Truth {
                piece = super::calls::number(piece);
            }
            if let Kind::Interval(_) = piece.of.kind {
                return Err(missing("an interval in a column"));
            }
            if piece.fixed.is_some() && piece.of.whole() {
                piece.of.room = if piece.of.bits().0 < 64 { 32 } else { 64 };
            }
            let short = piece.sql.rsplit('.').next().unwrap_or_default();
            let plain = matches!(item, Expr::Name(_)) || matches!(item, Expr::Named(of, _) if matches!(**of, Expr::Name(_)));
            let same = plain && piece.bind == ATOM && (short == ident(name)) && !piece.sql.ends_with(')');
            list.push(if same { piece.sql.clone() } else { format!("{} as {}", piece.sql, ident(name)) });
            columns.push((name.clone(), piece.of));
        }
        self.scope().spot = Spot::Clause;
        let mut filters = vec![];
        for filter in &select.filters {
            filters.push(self.test(filter, true)?);
        }
        let having = select.having.iter().map(|e| self.test(e, true)).collect::<Res<Vec<_>>>()?;
        let mut qualify = select.qualify.iter().map(|e| self.test(e, true)).collect::<Res<Vec<_>>>()?;
        self.scope().spot = Spot::Order;
        let order = |by: &Order| Order { by: place(&by.by), ..by.clone() };
        let sorted: Vec<Order> = select.order.iter().map(order).filter(|o| !matches!(o.by, Expr::Text(_) | Expr::Null)).collect();
        let mut order = self.order(&sorted)?;
        if let Some(all) = &select.order_all {
            order = vec![format!("all{}", if all.down { " desc" } else { "" })];
        }
        // `limit 1 by a` keeps the first row for each a
        let once = (!select.once.is_empty()).then(|| (Expr::Number("1".into()), None, select.once.clone()));
        if let Some((count, skip, by)) = select.each.clone().or(once) {
            if select.distinct {
                return Err(missing("`distinct` together with `limit … by`"));
            }
            self.scope().spot = Spot::Nowhere;
            let by = by.iter().map(|e| Ok(self.expr(&place(e))?.sql)).collect::<Res<Vec<_>>>()?;
            let mut inside = format!("partition by {}", by.join(", "));
            let inner = self.order(&sorted)?;
            if !inner.is_empty() {
                inside += &format!(" order by {}", inner.join(", "));
            }
            let (count, skip) = (whole(&count)?, skip.as_ref().map_or(Ok(0), whole)?);
            let test = match (count, skip) {
                (1, 0) => "= 1".to_string(),
                (n, 0) => format!("<= {n}"),
                (n, skip) => format!("between {} and {}", skip + 1, skip + n),
            };
            qualify.push(Piece::bound(format!("row_number() over ({inside}) {test}"), Kind::Truth, COMPARE));
        }
        if select.ties {
            let count = select.limit.as_ref().map_or(Ok(0), whole)?;
            qualify.push(Piece::bound(format!("rank() over (order by {}) <= {count}", order.join(", ")), Kind::Truth, COMPARE));
        }
        for (array, name) in std::mem::take(&mut self.scope().joined) {
            let one = format!("lateral (select unnest({array}) as {name}) as {name}_of");
            from += &if from.is_empty() {
                format!(" from (select unnest({array}) as {name}) as {name}_of")
            } else {
                format!(", {one}")
            };
        }

        let all = |tests: Vec<Piece>| match tests.as_slice() {
            [one] => one.sql.clone(),
            many => many.iter().map(|t| t.at(AND)).collect::<Vec<_>>().join(" and "),
        };
        let mut sql = format!("select {}{}{from}", if select.distinct { "distinct " } else { "" }, list.join(", "));
        if !filters.is_empty() {
            sql += &format!(" where {}", all(filters));
        }
        if !sets.is_empty() {
            sql += &format!(" group by grouping sets ({})", sets.join(", "));
        } else if select.group_all {
            sql += " group by all";
        } else if !keys.is_empty() {
            sql += &format!(" group by {}", keys.iter().map(|k| k.sql.as_str()).collect::<Vec<_>>().join(", "));
        }
        if !having.is_empty() {
            sql += &format!(" having {}", all(having));
        }
        if !qualify.is_empty() {
            sql += &format!(" qualify {}", all(qualify));
        }
        if !order.is_empty() {
            sql += &format!(" order by {}", order.join(", "));
        }
        for (word, count) in [("limit", select.limit.as_ref().filter(|_| !select.ties)), ("offset", select.offset.as_ref())] {
            if let Some(count) = count {
                sql += &format!(" {word} {}", whole(count)?);
            }
        }
        if sql.len() > 1_000_000 {
            return Err("its SQL is longer than a million letters when all of its names are written out".into());
        }
        Ok((sql, columns))
    }

    /// What ClickHouse calls a column that has no name of its own: `plus(a, 1)`.
    fn label(&self, expr: &Expr) -> String {
        let all = |list: &[Expr]| list.iter().map(|e| self.label(e)).collect::<Vec<_>>().join(", ");
        match expr {
            Expr::Name(path) => self.called(path),
            Expr::Number(n) => n.clone(),
            Expr::Text(t) => format!("'{}'", t.replace('\\', "\\\\").replace('\'', "\\'")),
            Expr::Null => "NULL".into(),
            Expr::Flag(yes) => yes.to_string(),
            Expr::Named(_, name) => name.clone(),
            Expr::Cast(of, to) => format!("CAST({}, '{}')", self.label(of), to.name()),
            Expr::Interval(of, unit) => format!("toInterval{}{}({})", unit[..1].to_uppercase(), &unit[1..], self.label(of)),
            Expr::Lambda(names, body) => format!("lambda(tuple({}), {})", names.join(", "), self.label(body)),
            Expr::Case { of, when, other } => {
                let when =
                    when.iter().map(|(a, b)| format!("{}, {}", self.label(a), self.label(b))).collect::<Vec<_>>().join(", ");
                let other = other.as_ref().map_or("NULL".to_string(), |e| self.label(e));
                match of {
                    Some(of) => format!("caseWithExpression({}, {when}, {other})", self.label(of)),
                    None => format!("multiIf({when}, {other})"),
                }
            }
            Expr::Call(c) if c.name == "array" => format!("[{}]", all(&c.args)),
            Expr::Call(c) if c.name == "tuple" => format!("({})", all(&c.args)),
            Expr::Call(c) => {
                let knobs = if c.knobs.is_empty() { String::new() } else { format!("({})", all(&c.knobs)) };
                let args = if matches!(c.args[..], [Expr::Star(..)]) { String::new() } else { all(&c.args) };
                let (more, test) = match &c.filter {
                    Some(test) if args.is_empty() => ("If", self.label(test)),
                    Some(test) => ("If", format!(", {}", self.label(test))),
                    None => ("", String::new()),
                };
                format!("{}{}{more}{knobs}({args}{test})", c.name, if c.distinct { "Distinct" } else { "" })
            }
            _ => String::new(),
        }
    }

    /// The name of a column in the result: `y`, or `b.y` if something else has the name `y` as well.
    fn called(&self, path: &[String]) -> String {
        let depth = self.scopes.len() - 1;
        let scope = &self.scopes[depth];
        let given = scope.aliases.iter().any(|a| a.name == path[0]) && !scope.places.iter().any(|p| p.name == path[0]);
        match self.seek(depth, path) {
            Some(Found { place, column, table: true, end }) if !given => {
                let own = &scope.places[place];
                let name = &own.columns[column].0;
                let twice = self.twice(place, name) || own.elsewhere.iter().any(|e| e.0 == *name);
                let table = if twice { format!("{}.", own.name) } else { String::new() };
                let part = path[end..].iter().map(|part| format!(".{part}")).collect::<String>();
                format!("{table}{name}{part}")
            }
            _ => path.join("."),
        }
    }

    /// Does something else in this `select` have the name of a column? With only two tables, the first of them does not mind the other.
    fn twice(&self, place: usize, name: &str) -> bool {
        let depth = self.scopes.len();
        let scope = &self.scopes[depth - 1];
        let given = scope.aliases.iter().any(|a| a.name == name) || self.values.iter().any(|v| v.0 == name && v.2 == depth);
        let tables: Vec<usize> = (0..scope.places.len()).filter(|i| !scope.places[*i].elements).collect();
        let first = tables.len() < 3 && tables.first() == Some(&place);
        given || !first && tables.iter().any(|i| *i != place && scope.places[*i].columns.iter().any(|c| c.0 == name))
    }

    pub fn order(&mut self, order: &[Order]) -> Res<Vec<String>> {
        let mut list = vec![];
        for by in order {
            let keys: Vec<&Expr> = match &by.by {
                Expr::Call(c) if c.name == "tuple" => c.args.iter().collect(),
                one => vec![one],
            };
            for key in keys {
                let key = self.expr(key)?;
                let first =
                    by.first.filter(|_| key.of.null).map_or("", |first| if first { " nulls first" } else { " nulls last" });
                if key.of.nan && by.down {
                    list.push(format!("isnan({})", key.sql)); // it stands behind the numbers in both directions
                }
                list.push(format!("{}{}{first}", key.sql, if by.down { " desc" } else { "" }));
            }
        }
        Ok(list)
    }

    /// One table of a `from`, with the word that joins it.
    fn join(&mut self, join: &Join) -> Res<String> {
        if let From::Arrays(list) = &join.table.of {
            return self.arrays(list, join.kind == "left array");
        }
        let (mut sql, place) = self.table(&join.table)?;
        let first = self.scope().places.is_empty();
        if first {
            self.scope().places.push(place);
            return Ok(format!(" from {sql}"));
        }
        let name = place.name.clone();
        let kind = join.kind.as_str();
        let before = self.scope().places.len();
        self.scope().places.push(place);
        let mut on = String::new();
        if let Some(test) = &join.on {
            let spot = std::mem::replace(&mut self.scope().spot, Spot::Nowhere);
            let test = self.test(test, true)?;
            self.scope().spot = spot;
            on = format!(" on {}", test.sql);
            if join.strict == "any" {
                // one row of the right table for each key is enough
                let Some(keys) = join.on.as_ref().and_then(|on| self.keys(on, before)) else {
                    return Err(missing("`any join` with something else than equal columns"));
                };
                sql = format!(
                    "(select * from {sql} qualify row_number() over (partition by {}) = 1) as {}",
                    keys.join(", "),
                    ident(&name)
                );
            }
        }
        if !join.using.is_empty() {
            on = format!(" using ({})", join.using.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", "));
            if join.strict == "any" {
                let keys = join.using.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", ");
                sql = format!("(select * from {sql} qualify row_number() over (partition by {keys}) = 1) as {}", ident(&name));
            }
        }
        let word = match (kind, join.strict.as_str()) {
            ("cross", _) => ", ",
            (_, "asof") if kind == "left" => " asof left join ",
            (_, "asof") => " asof join ",
            ("left" | "inner", "semi") => " semi join ",
            ("left" | "inner", "anti") => " anti join ",
            ("left", "any" | "") => " left join ",
            ("inner", "") => " join ",
            ("right", "") => " right join ",
            ("full", "") => " full join ",
            _ => return Err(missing(&format!("`{} {kind} join`", join.strict))),
        };
        let scope = self.scope();
        if kind == "left" && join.strict != "semi" {
            scope.places[before].optional = true;
        }
        if kind == "right" || kind == "full" {
            scope.places[..before].iter_mut().for_each(|p| p.optional = true);
            scope.places[before].optional |= kind == "full";
        }
        for column in &join.using {
            let of = |place: &Place| place.columns.iter().find(|c| c.0 == *column).map(|c| c.1.clone());
            let types: Vec<Type> = scope.places.iter().filter_map(of).collect();
            let kind = types.iter().skip(1).try_fold(types.first().cloned().unwrap_or(Kind::Nothing.into()), |a, b| a.both(b));
            scope.shared.retain(|s| s.0 != *column);
            scope.shared.push((column.clone(), Piece::new(ident(column), kind.unwrap_or(Kind::Nothing.into()))));
        }
        Ok(format!("{word}{sql}{on}"))
    }

    /// The columns of the last table that a condition compares with something of the others, if it does nothing else with them.
    fn keys(&mut self, on: &Expr, last: usize) -> Option<Vec<String>> {
        let tests: Vec<&Expr> = match on {
            Expr::Call(c) if c.name == "and" => c.args.iter().collect(),
            one => vec![one],
        };
        let own = |writer: &mut Writer, e: &Expr| {
            let Expr::Name(path) = e else { return None };
            let place = &writer.scope().places[last];
            let name = path.last()?;
            let mine = place.columns.iter().any(|c| c.0 == *name) && path.len() > 1 && path[path.len() - 2] == place.name;
            mine.then(|| ident(name))
        };
        tests
            .into_iter()
            .map(|test| match test {
                Expr::Call(c) if c.name == "equals" => own(self, &c.args[0]).or_else(|| own(self, &c.args[1])),
                _ => None,
            })
            .collect()
    }

    fn table(&mut self, table: &Table) -> Res<(String, Place)> {
        let place = |name: &str, columns: &Columns| Place { name: name.into(), columns: columns.clone(), ..Place::default() };
        match &table.of {
            From::Name(path) => {
                let short = path.last().unwrap();
                let name = table.alias.as_ref().unwrap_or(short);
                let own = self.tables.iter().rev().find(|t| path.len() == 1 && t.0 == *short);
                if let Some((_, columns)) = own {
                    let alias = if name == short { String::new() } else { format!(" as {}", ident(name)) };
                    return Ok((format!("{}{alias}", ident(short)), place(name, columns)));
                }
                if path.join(".") == "system.one" {
                    return Ok((
                        format!("(select 0 as dummy) as {}", ident(name)),
                        place(name, &vec![("dummy".into(), UINT8.into())]),
                    ));
                }
                let find = self.find;
                let Some(found) = find(path) else {
                    return Err(format!("it reads {}, which dbt does not know: make it a source", path.join(".")));
                };
                if found.columns.is_empty() {
                    let why = if found.outside {
                        "dbt leaves a source with a `database` out of catalog.json. ClickHouse has only schemas, so take that line away"
                    } else {
                        "it was not there when dbt wrote catalog.json"
                    };
                    return Err(format!("the columns of {} are not known: {why}", path.join(".")));
                }
                twins(&found.columns)?;
                let full = found.name.iter().map(|n| quote(n)).collect::<Vec<_>>().join(".");
                let sql = match &found.last {
                    Some(last) if table.last => self.last(&full, found, last)?,
                    None if table.last => {
                        return Err(format!(
                            "FINAL on {} needs a known ReplacingMergeTree engine and sorting key",
                            path.join(".")
                        ));
                    }
                    _ => full,
                };
                Ok((format!("{sql} as {}", ident(name)), place(name, &found.columns)))
            }
            From::Query(query) => {
                let (sql, columns) = self.query(query, false)?;
                twins(&columns)?;
                let name = table.alias.clone().unwrap_or_else(|| self.fresh("t"));
                Ok((format!("({sql}) as {}", ident(&name)), place(&name, &columns)))
            }
            From::Call(function, args) if function.eq_ignore_ascii_case("values") => {
                let name = table.alias.clone().unwrap_or_else(|| self.fresh("t"));
                let (head, rows) = match args.split_first() {
                    Some((Expr::Text(head), rows)) if !rows.is_empty() => (Type::read(&format!("Tuple({head})")).kind, rows),
                    _ => (Kind::Nothing, args.as_slice()),
                };
                let mut rows = rows.iter().map(|row| self.expr(row)).collect::<Res<Vec<_>>>()?;
                let mut columns = Columns::new();
                for i in 0..rows.first().map_or(0, |row| row.inside.len().max(1)) {
                    let cells = rows.iter().map(|row| row.inside.get(i).unwrap_or(row).clone()).collect();
                    let (cells, of) = super::calls::unify(cells)?;
                    let given = if let Kind::Tuple(parts) = &head { parts.get(i).cloned() } else { None };
                    let (column, of) =
                        given.map_or((format!("c{}", i + 1), of), |(name, of)| (name.unwrap_or(format!("c{}", i + 1)), of));
                    for (row, cell) in rows.iter_mut().zip(cells) {
                        let cell = super::functions::convert(cell, &of, super::functions::How::Cast)?;
                        if row.inside.is_empty() { *row = cell } else { row.inside[i] = cell }
                    }
                    columns.push((column, of));
                }
                let cells = |row: &Piece| {
                    if row.inside.is_empty() {
                        row.sql.clone()
                    } else {
                        row.inside.iter().map(|c| c.sql.as_str()).collect::<Vec<_>>().join(", ")
                    }
                };
                let rows = rows.iter().map(|row| format!("({})", cells(row))).collect::<Vec<_>>().join(", ");
                let names = columns.iter().map(|c| ident(&c.0)).collect::<Vec<_>>().join(", ");
                Ok((format!("(values {rows}) as {}({names})", ident(&name)), place(&name, &columns)))
            }
            From::Call(function, args) => {
                let name = table.alias.clone().unwrap_or_else(|| function.clone());
                let args = args.iter().map(|a| self.expr(a)).collect::<Res<Vec<_>>>()?;
                let sql = |from: usize, to: usize| args[from..to].iter().map(|a| a.sql.as_str()).collect::<Vec<_>>().join(", ");
                let (sql, column) = match (function.to_ascii_lowercase().as_str(), args.len()) {
                    ("numbers", 1) => (format!("range(0, {})", sql(0, 1)), "number"),
                    ("numbers", 2) => (format!("range({0}, {0} + {1})", args[0].at(PLUS), args[1].at(PLUS)), "number"),
                    ("generateseries" | "generate_series", 2 | 3) => {
                        (format!("generate_series({})", sql(0, args.len())), "generate_series")
                    }
                    _ => return Err(missing(&format!("the table function `{function}`"))),
                };
                let columns = vec![(column.to_string(), UINT64.into())];
                Ok((format!("{sql} as {}({column})", ident(&name)), place(&name, &columns)))
            }
            From::Arrays(_) => unreachable!(),
        }
    }

    /// `final`: the last version of each row.
    fn last(&mut self, table: &str, found: &Relation, last: &Last) -> Res<String> {
        let keys = last.key.iter().map(|e| self.alone(e, &found.columns)).collect::<Res<Vec<_>>>()?;
        let keys = if keys.is_empty() { String::new() } else { format!("partition by {}", keys.join(", ")) };
        let order = last.version.as_ref().map_or(String::new(), |v| format!(" order by {} desc", ident(v)));
        let kept = format!("row_number() over ({}) = 1", format!("{keys}{order}").trim());
        let gone =
            last.deleted.as_ref().map(|d| format!("select * from (select * from {table} qualify {kept}) where {} = 0", ident(d)));
        Ok(format!("({})", gone.unwrap_or(format!("select * from {table} qualify {kept}"))))
    }

    /// An expression over the columns of one table, as `order_by` has them.
    pub fn alone(&mut self, expr: &Expr, columns: &Columns) -> Res<String> {
        let place = Place { name: "_sin_all".into(), columns: columns.clone(), ..Place::default() };
        self.scopes.push(Scope { places: vec![place], ..Scope::default() });
        let piece = self.expr(expr);
        self.scopes.pop();
        Ok(piece?.sql)
    }

    /// `array join tags as tag`: a row for each element. Without a name of their own the elements take the place of the column.
    fn arrays(&mut self, list: &[Expr], left: bool) -> Res<String> {
        let depth = self.scopes.len() - 1;
        let mut arrays = vec![];
        for one in list {
            let (of, alias) = match one {
                Expr::Named(of, name) => (of.as_ref(), Some(name)),
                of => (of, None),
            };
            let path = if let Expr::Name(path) = of { path.as_slice() } else { &[] };
            let own = self.seek(depth, path).filter(|f| f.end == path.len() && alias.is_none()).map(|f| (f.place, f.column));
            // `array join events` with the columns `events.id` and `events.name`
            let parts = if own.is_none() { self.nested(path) } else { vec![] };
            for (place, column) in &parts {
                let (table, column) = (&self.scopes[depth].places[*place], *column);
                let name = table.columns[column].0.clone();
                let array = self.column(depth, &[table.name.clone(), name.clone()])?;
                let short = name.split_once('.').map_or("", |n| n.1).to_string();
                let title = alias.map_or(name, |alias| format!("{alias}.{short}"));
                arrays.extend(array.map(|array| (alias.is_none().then_some((*place, column)), title, array)));
            }
            if parts.is_empty() {
                arrays.push((own, alias.cloned().unwrap_or_else(|| self.label(of)), self.expr(of)?));
            }
        }
        let name = self.fresh("a");
        let mut place = Place { name: name.clone(), elements: true, ..Place::default() };
        let (mut items, mut counts) = (vec![], vec![]);
        for (i, (own, title, array)) in arrays.into_iter().enumerate() {
            let element = match array.of.kind.clone() {
                Kind::Array(of) => *of,
                Kind::Map(key, value) => Kind::Tuple(vec![(Some("keys".into()), *key), (Some("values".into()), *value)]).into(),
                _ => return Err(missing(&format!("`array join` with {}", array.of.name()))),
            };
            let sql = if let Kind::Map(..) = array.of.kind { format!("map_entries({})", array.sql) } else { array.sql.clone() };
            counts.push(format!("len({sql})"));
            items.push(format!("unnest({sql}) as _{i}"));
            let piece = Piece::new(format!("{name}._{i}"), element.clone());
            let piece = if left && !element.null { piece.filled()? } else { piece };
            let (table, title) = match own {
                Some((table, column)) => {
                    let table = &mut self.scope().places[table];
                    table.columns[column].1 = element;
                    let title = table.columns[column].0.clone();
                    (table, title)
                }
                None => {
                    place.columns.push((title.clone(), element));
                    (&mut place, title)
                }
            };
            table.elsewhere.retain(|e| e.0 != title);
            table.elsewhere.push((title, piece));
        }
        // ClickHouse stops if they are not of the same length
        let even = if counts.len() > 1 {
            let other = counts[1..].iter().map(|c| format!("{c} != {}", counts[0])).collect::<Vec<_>>().join(" or ");
            format!(" where case when {other} then error('Sizes of ARRAY-JOIN-ed arrays do not match') else true end")
        } else {
            String::new()
        };
        let first = self.scope().places.is_empty();
        self.scope().places.push(place);
        let sql = format!("(select {}{even}) as {name}", items.join(", "));
        Ok(match (first, left) {
            (true, _) => format!(" from {sql}"),
            (_, true) => format!(" left join lateral {sql} on true"),
            _ => format!(", lateral {sql}"),
        })
    }

    /// The columns that a star stands for, with the names that they get.
    pub fn star(&self, table: &[String], like: Option<&str>, changes: &[Change]) -> Res<Vec<(Expr, String)>> {
        // each with the name that it has in its table
        let mut items: Vec<(Expr, String, &str)> = vec![];
        let scope = &self.scopes[self.scopes.len() - 1];
        for (i, place) in
            scope.places.iter().enumerate().filter(|(_, p)| !p.elements && table.last().is_none_or(|t| *t == p.name))
        {
            if !table.is_empty() && !place.elsewhere.is_empty() {
                return Err(missing(&format!("`{}.*` beside an `array join` without a new name", place.name)));
            }
            for (column, _) in &place.columns {
                let also = |p: &Place| p.columns.iter().any(|c| c.0 == *column);
                if table.is_empty() && scope.shared.iter().any(|s| s.0 == *column) {
                    if !scope.places[..i].iter().any(also) {
                        items.push((Expr::Name(vec![column.clone()]), column.clone(), column));
                    }
                    continue;
                }
                let hidden = scope.places.len() > 1 || scope.aliases.iter().any(|a| a.name == *column);
                let path = if hidden { vec![place.name.clone(), column.clone()] } else { vec![column.clone()] };
                let twice = self.twice(i, column) || scope.places.iter().any(|p| p.elements && also(p));
                items.push((Expr::Name(path), if twice { format!("{}.{column}", place.name) } else { column.clone() }, column));
            }
        }
        if items.is_empty() {
            return Err("sin finds no columns for a `*`".into());
        }
        let fits =
            |like: &str, name: &str| super::fits::fits(like, name).ok_or_else(|| missing(&format!("the pattern `{like}`")));
        if let Some(like) = like {
            let fit = items.iter().map(|i| fits(like, i.2)).collect::<Res<Vec<_>>>()?;
            items = items.into_iter().zip(fit).filter_map(|(item, fit)| fit.then_some(item)).collect();
        }
        for change in changes {
            match change {
                Change::Except(names) => items.retain(|i| !names.iter().any(|name| name == i.2)),
                Change::Unlike(like) => {
                    let fit = items.iter().map(|i| fits(like, i.2)).collect::<Res<Vec<_>>>()?;
                    items = items.into_iter().zip(fit).filter_map(|(item, fit)| (!fit).then_some(item)).collect();
                }
                Change::Replace(list) => {
                    for new in list {
                        let Expr::Named(of, name) = new else { continue };
                        items.iter_mut().filter(|i| i.2 == name).for_each(|i| (i.0, i.1) = ((**of).clone(), name.clone()));
                    }
                }
                Change::Apply(Expr::Name(function)) => {
                    for item in &mut items {
                        item.0 = call(&function[0], vec![item.0.clone()]);
                        item.1 = format!("{}({})", function[0], item.1);
                    }
                }
                Change::Apply(Expr::Lambda(names, body)) => {
                    for item in &mut items {
                        item.0 = put(body, &names[0], &item.0);
                        item.1 = self.label(&item.0);
                    }
                }
                Change::Apply(_) => return Err(missing("this `apply`")),
            }
        }
        Ok(items.into_iter().map(|(of, name, _)| (of, name)).collect())
    }

    /// What a name stands for: something that a lambda gets, a name that the `select` gives, a value of a `with`, or a column.
    pub fn name(&mut self, path: &[String]) -> Res<Piece> {
        if let Some(i) = self.lambdas.iter().rposition(|l| l.0 == path[0]) {
            let piece = self.lambdas[i].1.clone();
            return parts_of(piece, &path[1..]);
        }
        for depth in (0..self.scopes.len()).rev() {
            if let Some(found) = self.alias(depth, path)? {
                return Ok(found);
            }
            if let Some(found) = self.value(depth + 1, path)? {
                return Ok(found);
            }
            if let Some(found) = self.column(depth, path)? {
                return Ok(found);
            }
        }
        match self.value(0, path)? {
            Some(found) => Ok(found),
            None => Err(format!("sin does not find what `{}` is", path.join("."))),
        }
    }

    /// A value of a `with`, as the `select` sees it that stands behind the `with`.
    fn value(&mut self, depth: usize, path: &[String]) -> Res<Option<Piece>> {
        let busy = self.busy.contains(&(depth, path[0].clone()));
        let own = self.values.iter().rev().find(|v| v.0 == path[0] && (v.2 == depth || depth == 0)).filter(|_| !busy);
        let Some((_, value, _)) = own.cloned() else { return Ok(None) };
        if path.len() > 1 && depth > 0 && self.scopes[depth - 1].places.iter().any(|p| p.name == path[0]) {
            return Ok(None);
        }
        let last = self.scopes.len();
        let piece = match self.elsewhere(depth, Some(&path[0]), &value) {
            Err(_) if depth != last => self.elsewhere(last, Some(&path[0]), &value)?,
            piece => piece?,
        };
        parts_of(piece, &path[1..]).map(Some)
    }

    /// An expression as the scope sees it in which it stands.
    fn elsewhere(&mut self, depth: usize, busy: Option<&str>, expr: &Expr) -> Res<Piece> {
        let inner = self.scopes.split_off(depth.min(self.scopes.len()));
        let lambdas = std::mem::take(&mut self.lambdas);
        busy.iter().for_each(|name| self.busy.push((depth, name.to_string())));
        let spot = self.scopes.last_mut().map(|s| std::mem::replace(&mut s.spot, Spot::Nowhere));
        let piece = self.expr(expr);
        if let (Some(scope), Some(spot)) = (self.scopes.last_mut(), spot) {
            scope.spot = spot;
        }
        if busy.is_some() {
            self.busy.pop();
        }
        self.lambdas = lambdas;
        self.scopes.extend(inner);
        piece
    }

    /// `max(day) as day`: in here, `day` is the column.
    pub fn named(&mut self, of: &Expr, name: &str) -> Res<Piece> {
        self.busy.push((self.scopes.len(), name.to_string()));
        let piece = self.expr(of);
        self.busy.pop();
        piece
    }

    fn alias(&mut self, depth: usize, path: &[String]) -> Res<Option<Piece>> {
        let scope = &self.scopes[depth];
        let Some(i) = scope.aliases.iter().position(|a| a.name == path[0]) else { return Ok(None) };
        let place = scope.places.iter().any(|p| p.name == path[0]);
        if self.busy.contains(&(depth + 1, path[0].clone())) || path.len() > 1 && place {
            return Ok(None);
        }
        let (of, item) = (Rc::clone(&scope.aliases[i].of), scope.aliases[i].item);
        // inside of its own definition a name means the column
        if let Expr::Name(own) = of.as_ref()
            && own.len() == 1
            && own == path
        {
            return Ok(None);
        }
        let known = |scope: &Scope| {
            let same = |name: &str| name.eq_ignore_ascii_case(&path[0]);
            let twice = scope.aliases.iter().filter(|a| same(&a.name)).count() > 1;
            let column = scope.places.iter().any(|p| p.columns.iter().any(|c| same(&c.0)));
            match scope.spot {
                Spot::Item(at) => item < at && !twice && !column,
                Spot::Order => item < usize::MAX && !twice && (!column || path.len() == 1 && self.lambdas.is_empty()),
                Spot::Clause => item < usize::MAX && !twice && !column,
                Spot::Nowhere => false,
            }
        };
        let by_name = depth + 1 == self.scopes.len() && known(&self.scopes[depth]);
        let full = self.elsewhere(depth + 1, Some(&path[0]), &of)?;
        // DuckDB does not know the name of an expression that has a query in it, or something that can stop
        let hidden = ["(select ", "error(", "random()", "uuid()"].iter().any(|word| full.sql.contains(word));
        let piece = if by_name && full.fixed.is_none() && full.inside.is_empty() && !hidden {
            Piece { sql: ident(&path[0]), bind: ATOM, ..full }
        } else {
            full
        };
        parts_of(piece, &path[1..]).map(Some)
    }

    /// The column that a name means.
    fn seek(&self, depth: usize, path: &[String]) -> Option<Found> {
        let scope = &self.scopes[depth];
        // elements of an array go before the columns, and a table can be named in front of the column
        let all: Vec<usize> = (0..scope.places.len()).collect();
        let (elements, tables): (Vec<usize>, Vec<usize>) = all.into_iter().partition(|p| scope.places[*p].elements);
        let mut found = vec![];
        for p in elements.into_iter().rev().chain(tables) {
            let place = &scope.places[p];
            for skip in (0..path.len().min(3)).rev() {
                if skip > 0 && place.name != path[skip - 1] {
                    continue;
                }
                // a column can have dots in its name
                for end in (skip + 1..=path.len()).rev() {
                    let name = path[skip..end].join(".");
                    if let Some(column) = place.columns.iter().position(|c| c.0 == name) {
                        found.push(Found { place: p, column, table: skip > 0, end });
                    }
                }
            }
        }
        // `tier.name` is no part of a column `tier` that is a text, but a column of another table with this name
        let fits =
            |f: &Found| parts_of(Piece::new("", scope.places[f.place].columns[f.column].1.clone()), &path[f.end..]).is_ok();
        let best = found.iter().position(fits).unwrap_or(0);
        found.into_iter().nth(best)
    }

    /// The columns `events.id` and `events.name`, for the name `events`.
    fn nested(&self, path: &[String]) -> Vec<(usize, usize)> {
        let mut found = vec![];
        for (p, place) in self.scopes.last().iter().flat_map(|s| s.places.iter().enumerate()) {
            let head = match path {
                [name] => format!("{name}."),
                [table, name] if *table == place.name => format!("{name}."),
                _ => continue,
            };
            found.extend((0..place.columns.len()).filter(|c| place.columns[*c].0.starts_with(&head)).map(|c| (p, c)));
        }
        found
    }

    fn column(&mut self, depth: usize, path: &[String]) -> Res<Option<Piece>> {
        let Some(Found { place: p, column, table, end }) = self.seek(depth, path) else { return Ok(None) };
        let scope = &self.scopes[depth];
        let place = &scope.places[p];
        let (name, of) = place.columns[column].clone();
        let same = |other: &str| other.eq_ignore_ascii_case(&name);
        let known = place.elsewhere.iter().chain(scope.shared.iter().filter(|_| !table)).find(|s| s.0 == name);
        let mut piece = match known {
            Some((_, piece)) => piece.clone(),
            None => {
                let twice =
                    scope.places.iter().enumerate().any(|(i, o)| same(&o.name) || i != p && o.columns.iter().any(|c| same(&c.0)));
                let hidden = scope.aliases.iter().any(|a| same(&a.name)) || depth + 1 < self.scopes.len();
                let sql =
                    if table || twice || hidden { format!("{}.{}", ident(&place.name), ident(&name)) } else { ident(&name) };
                let piece = Piece::new(sql, of);
                if !place.optional {
                    piece
                } else if self.nulls && !matches!(piece.of.kind, Kind::Array(_) | Kind::Map(..) | Kind::Tuple(_)) {
                    piece.or_null(true)
                } else if piece.of.null {
                    piece
                } else {
                    piece.filled()?
                }
            }
        };
        // `grouping sets` leave a key out of some rows, however its table is named here and there
        let short = |sql: &str| sql.rsplit('.').next().unwrap_or_default().to_string();
        let same = |a: &str, b: &str| a == b || a.contains('.') != b.contains('.') && short(a) == short(b);
        if self.scopes[depth].keys.iter().any(|k| same(&k.sql, &piece.sql)) && !piece.of.null {
            piece = piece.filled()?;
        }
        parts_of(piece, &path[end..]).map(Some)
    }

    /// Runs with no names of the `select` in reach: DuckDB does not know them everywhere.
    pub fn apart<T>(&mut self, run: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let spot = self.scopes.last_mut().map(|s| std::mem::replace(&mut s.spot, Spot::Nowhere));
        let done = run(self);
        if let (Some(scope), Some(spot)) = (self.scopes.last_mut(), spot) {
            scope.spot = spot;
        }
        done
    }

    /// Is this an aggregate over all rows, of which there may be none?
    pub fn whole(&self) -> bool {
        self.scopes.last().is_some_and(|s| s.whole)
    }

    pub fn window(&self, name: &str) -> Option<Window> {
        self.scopes.last()?.windows.iter().find(|w| w.0 == name).map(|w| w.1.clone())
    }

    /// `arrayJoin(tags)`: the name of the elements, which stand beside the tables.
    pub fn joined(&mut self, array: &str) -> String {
        if let Some((_, name)) = self.scope().joined.iter().find(|j| j.0 == array) {
            return name.clone();
        }
        let name = self.fresh("j");
        self.scope().joined.push((array.to_string(), name.clone()));
        name
    }

    /// The columns of a table with this name, for `x in table`.
    pub fn listed(&mut self, path: &[String]) -> Res<(String, Columns)> {
        let table = Table { of: From::Name(path.to_vec()), alias: None, last: false };
        let (sql, place) = self.table(&table)?;
        Ok((format!("select * from {sql}"), place.columns))
    }
}

/// The parts of a tuple: `pair.name.first`.
fn parts_of(mut piece: Piece, path: &[String]) -> Res<Piece> {
    for part in path {
        piece = super::calls::element(&piece, &Expr::Text(part.clone()))?;
    }
    Ok(piece)
}

/// DuckDB takes `Id` and `id` for the same name.
fn twins(columns: &Columns) -> Res<()> {
    let low: Vec<String> = columns.iter().map(|c| c.0.to_ascii_lowercase()).collect();
    let twin = (1..low.len()).find(|i| low[..*i].contains(&low[*i]));
    twin.map_or(Ok(()), |i| {
        Err(format!("two columns are called {}, and DuckDB does not tell large letters from small ones", columns[i].0))
    })
}

pub fn mixed(one: &Type, other: &Type) -> String {
    format!("it mixes {} and {}, and sin does not know what ClickHouse makes of them", one.name(), other.name())
}

/// A number that is written down, for `limit`.
fn whole(expr: &Expr) -> Res<u64> {
    match expr {
        Expr::Number(n) => n.parse().map_err(|_| missing("a `limit` that is no whole number")),
        Expr::Cast(of, _) => whole(of),
        _ => Err(missing("a `limit` that is computed")),
    }
}

/// The body of a lambda with something in the place of its name.
fn put(body: &Expr, name: &str, with: &Expr) -> Expr {
    let put_in = |e: &Expr| put(e, name, with);
    match body {
        Expr::Name(path) if path.len() == 1 && path[0] == name => with.clone(),
        Expr::Call(c) => Expr::Call(Box::new(Call { args: c.args.iter().map(put_in).collect(), ..(**c).clone() })),
        Expr::Cast(of, kind) => Expr::Cast(Box::new(put_in(of)), kind.clone()),
        Expr::Case { of, when, other } => Expr::Case {
            of: of.as_ref().map(|e| Box::new(put_in(e))),
            when: when.iter().map(|(a, b)| (put_in(a), put_in(b))).collect(),
            other: other.as_ref().map(|e| Box::new(put_in(e))),
        },
        other => other.clone(),
    }
}

pub fn literal(value: &str) -> Piece {
    Piece { fixed: Some(value.to_string()), ..Piece::new(text(value), Kind::Text) }
}
