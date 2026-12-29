//! Which values are worth trying in a column: a few ordinary ones, those that the SQL talks about, and those that make every condition true
//! somewhere and false somewhere, and every function change something. The expressions of the SQL are tried on them, so DuckDB decides.
use crate::edges::{Axis, Scale};
use crate::engine::{Engine, Res};
use crate::fields::{Fields, INSIDE, brief, nested, sample};
use crate::origin::{Col, FIXED, Note, Noted, Origin, Term, column_name, fixed, glued};
use crate::project::Column;
use crate::rare::{Answer, Hints, Trial, cover};
use crate::sql::{Clock, Kind, Sql, text, unquote};
use crate::tree::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    Int,
    Float,
    Text,
    Bool,
    Date,
    Time,
    List,
    Other,
}

pub fn class(kind: &str) -> Class {
    if kind.ends_with(']') {
        return Class::List;
    }
    match kind.split(['(', ' ']).next().unwrap_or("").to_ascii_lowercase().as_str() {
        "tinyint" | "smallint" | "integer" | "int" | "bigint" | "hugeint" | "utinyint" | "usmallint" | "uinteger" | "ubigint"
        | "uhugeint" => Class::Int,
        "decimal" | "numeric" if kind.replace(' ', "").ends_with(",0)") => Class::Int,
        "float" | "double" | "real" | "decimal" | "numeric" => Class::Float,
        "varchar" | "text" | "string" => Class::Text,
        "boolean" | "bool" => Class::Bool,
        "date" => Class::Date,
        "timestamp" | "timestamptz" | "datetime" | "timestamp_s" | "timestamp_ms" | "timestamp_ns" => Class::Time,
        _ => Class::Other,
    }
}

/// A column that has to be what an expression makes of another column, as in `on month = strftime(day, '%Y-%m')`.
#[derive(Clone)]
pub struct Link {
    pub from: Col,
    pub to: Vec<Col>,
    pub how: String,
    pub number: bool, // it is the same number in another type
    pub gives: HashMap<String, String>,
}

impl Link {
    /// Takes down what it makes of these values, and returns what fits into the other column.
    fn learn(&mut self, values: &[String], rows: &Range<usize>, answer: &HashMap<usize, Answer>) -> HashSet<String> {
        let mut fits = HashSet::new();
        for (row, value) in rows.clone().zip(values) {
            let Some(made) = answer.get(&row).and_then(Answer::is) else { continue };
            let odd = made.strip_prefix('\u{1}');
            fits.extend(odd.is_none().then(|| made.to_string()));
            self.gives.insert(value.clone(), odd.unwrap_or(made).to_string());
        }
        fits
    }
}

/// A text that does not fit, as in `amount::int`, and what DuckDB says about it.
pub struct Strict {
    pub column: Col,
    pub value: String,
    pub said: String,
}

pub struct Values {
    pub pools: BTreeMap<Col, Vec<String>>, // of the columns that matter, the most ordinary value first; NULL is not among them
    pub known: BTreeMap<Col, Vec<String>>, // what the SQL expects in a text: after `=` and `in`
    pub links: Vec<Link>,
    pub strict: Vec<Strict>,
    pub unfit: BTreeMap<Col, Vec<String>>, // all texts that some expression does not take
    pub edges: HashSet<(Col, String)>,     // where a condition on what the SQL makes of the column changes
    pub odd: HashSet<(Col, String)>,       // values that the SQL does not mention and hardly any row has
    same: BTreeMap<Col, Col>,              // columns that are compared with each other, by a common representative
    equal: BTreeMap<Col, Col>,             // those that have to be equal
}

/// What the columns look like, if they are texts that something is made of.
enum Shape {
    Like(Class),
    Dated(String), // a day, written in this way
    Such(String),
}

/// A way to compute something, and the columns that it needs.
struct Way {
    sql: String,
    from: Vec<Col>,
}

type Answers = Vec<HashMap<usize, Answer>>;

/// Something that the SQL compares an expression with.
struct Said<'t> {
    term: &'t Term,
    sign: &'static str,
    test: bool,
    value: String,
    part: bool, // it is one of many values in a table that always contains the same
    rank: u8,   // how new it is to one of two versions
}

/// So many rows of a table that always contains the same are worth a look.
pub const FEW: usize = 8;

/// So many conditions are followed along the values of a column.
const AXES: usize = 40;

const PLAIN: [&str; 4] = ["a", "b", "c", ""];
/// What a text can look like that is read as something else.
pub const SHAPES: [&str; 5] = ["a", "1", "2.5", "2026-03-01", "2026-03-01 10:00:00"];

/// Asks for many things at once. One that DuckDB does not take must not spoil the others.
pub fn gather(engine: &mut Engine, parts: &[String], found: &mut Vec<Value>) {
    if !parts.is_empty() {
        match engine.ask(&parts.join("\nunion all ")) {
            Ok(rows) => found.extend(rows),
            Err(_) if parts.len() > 1 => {
                let (a, b) = parts.split_at(parts.len() / 2);
                gather(engine, a, found);
                gather(engine, b, found);
            }
            Err(_) => {}
        }
    }
}

/// The values of expressions without columns, as text.
pub fn ask(engine: &mut Engine, all: &[String]) -> Vec<Option<String>> {
    let parts: Vec<String> = all.iter().enumerate().map(|(k, e)| format!("select {k} as k, ({e})::varchar as v")).collect();
    let (mut rows, mut found) = (vec![], vec![None; all.len()]);
    gather(engine, &parts, &mut rows);
    rows.iter().for_each(|r| found[r["k"].as_u64().unwrap_or_default() as usize] = r["v"].as_str().map(str::to_string));
    found
}

/// Expressions as SQL. DuckDB writes them, as it has read them.
pub fn written(engine: &mut Engine, all: &[&Tree]) -> Vec<Option<String>> {
    let query = |e: &Tree| {
        format!(
            r#"{{"error":false,"statements":[{{"node":{{"type":"SELECT_NODE","cte_map":{{}},"select_list":[{e}],"from_table":{{"type":"EMPTY"}},"aggregate_handling":"STANDARD_HANDLING"}}}}]}}"#
        )
    };
    let all: Vec<String> = all.iter().map(|e| format!("json_deserialize_sql({}::json)", text(&query(e)))).collect();
    ask(engine, &all).into_iter().map(|t| Some(t?.strip_prefix("SELECT ")?.trim_end_matches(';').to_string())).collect()
}

fn col(e: &Tree) -> Option<Col> {
    let (table, column) = e["column_names"][0].as_str()?.strip_prefix("_sin_")?.split_once('_')?;
    Some((table.parse().ok()?, column.parse().ok()?))
}

/// Finds the columns that stand at the same places of two expressions, if these are the same otherwise.
fn matching(a: &Tree, b: &Tree, pairs: &mut Vec<(Col, Col)>) -> bool {
    match (col(a).zip(col(b)), a, b) {
        (Some(pair), ..) => {
            pairs.push(pair);
            true
        }
        (_, Tree::Map(x), Tree::Map(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| y.iter().find(|(l, _)| l == k).is_some_and(|(_, w)| matching(v, w, pairs)))
        }
        (_, Tree::List(x), Tree::List(y)) => x.len() == y.len() && x.iter().zip(&**y).all(|(v, w)| matching(v, w, pairs)),
        _ => a == b,
    }
}

fn root(same: &BTreeMap<Col, Col>, mut c: Col) -> Col {
    while let Some(next) = same.get(&c) {
        c = *next;
    }
    c
}

impl Values {
    /// Columns that are compared with each other have the same root.
    pub fn root(&self, c: Col) -> Col {
        root(&self.same, c)
    }

    /// Columns that have to be equal have the same twin.
    pub fn twin(&self, c: Col) -> Col {
        root(&self.equal, c)
    }

    pub fn has_twin(&self, c: Col) -> bool {
        self.equal.contains_key(&c) || self.equal.values().any(|t| *t == c)
    }

    pub fn choose(engine: &mut Engine, origin: &Origin, tables: &[&[Column]], when: &When, compared: bool) -> Res<Values> {
        // a field of a JSON text or of a struct is a column of its own, until they are put together
        let around = origin
            .watched
            .iter()
            .filter(|c| c.0 < tables.len())
            .map(|c| (*c, tables[c.0][c.1].kind.clone()))
            .filter(|(_, kind)| textual(kind));
        let fields = Fields::find(origin, around.collect());
        let kind = |c: &Col| if c.0 == INSIDE { fields.kind(*c) } else { tables[c.0][c.1].kind.as_str() };
        let watched: BTreeSet<Col> = origin.watched.iter().copied().chain(fields.all()).collect();
        let here = |t: &Term| t.from.iter().copied().filter(|c| watched.contains(c)).collect::<Vec<Col>>();
        // the columns whose value it is, or can come from
        let whose = |t: &Term| here(t).into_iter().filter(|c| t.copy.is_empty() || t.copy.contains(c)).collect::<Vec<Col>>();
        let seen = |noted: &Noted| {
            let note = match &noted.note {
                Note::Compared { left, sign, right } => {
                    Note::Compared { left: fields.seen(left), sign, right: fields.seen(right) }
                }
                Note::Applied { whole, inner } => Note::Applied { whole: fields.seen(whole), inner: fields.seen(inner) },
                _ => return None,
            };
            Some(Noted { note, test: noted.test })
        };
        let changed: Vec<Noted> = if fields.is_empty() { vec![] } else { origin.active().filter_map(seen).collect() };
        let notes: Vec<&Noted> = if fields.is_empty() { origin.active().collect() } else { changed.iter().collect() };

        // every expression as SQL
        let mut trees: Vec<&Tree> = vec![];
        for noted in &notes {
            match &noted.note {
                Note::Compared { left: a, right: b, .. } | Note::Applied { whole: a, inner: b } => {
                    trees.extend(a.sql.iter().chain(&b.sql))
                }
                _ => {}
            }
        }
        let mut seen = HashSet::new();
        trees.retain(|t| seen.insert(*t));
        let texts = written(engine, &trees);
        let names: HashMap<&Tree, String> = trees.iter().zip(texts).filter_map(|(tree, sql)| Some((*tree, sql?))).collect();
        let sql = |t: &Tree| names.get(t).cloned();
        let own = |e: &Tree| fields.columns(e).into_iter().filter(|c| watched.contains(c)).collect::<Vec<Col>>();
        let ways = |t: &Term| t.sql.iter().filter_map(|e| Some(Way { sql: sql(e)?, from: own(e) })).collect::<Vec<Way>>();

        // columns that are compared with each other get the same values, or no join would ever find a partner
        let mut same: BTreeMap<Col, Col> = BTreeMap::new();
        let mut equal: BTreeMap<Col, Col> = BTreeMap::new();
        let mut links: Vec<Link> = vec![];
        for noted in &notes {
            let Note::Compared { left, right, sign } = &noted.note else { continue };
            let (a, b) = (here(left), here(right));
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let copied = |t: &Term| t.copy.iter().copied().filter(|c| c.0 < FIXED).collect::<Vec<Col>>();
            let (x, y) = (copied(left), copied(right));
            let mut pairs: Vec<(Col, Col)> = x.iter().flat_map(|a| y.iter().map(move |b| (*a, *b))).collect();
            if pairs.is_empty() && ["=", "<>"].contains(sign) {
                for i in 0..left.sql.len().max(right.sql.len()) {
                    let mut found = vec![];
                    if !left.sql.is_empty()
                        && !right.sql.is_empty()
                        && matching(&left.sql[i % left.sql.len()], &right.sql[i % right.sql.len()], &mut found)
                    {
                        pairs.extend(found.into_iter().filter(|(a, b)| a.0 < FIXED && b.0 < FIXED));
                    }
                }
                for (made, from, to) in [(left, &a, &y), (right, &b, &x)] {
                    if pairs.is_empty() && from.len() == 1 && !to.is_empty() {
                        links.extend(ways(made).into_iter().map(|w| Link {
                            from: from[0],
                            to: to.clone(),
                            how: w.sql,
                            number: false,
                            gives: HashMap::new(),
                        }));
                    }
                }
                if pairs.is_empty() && links.is_empty() && a.len() == 1 && b.len() == 1 {
                    pairs.push((a[0], b[0]));
                }
            }
            for (a, b) in pairs {
                let alike = class(kind(&a)) == class(kind(&b));
                let (x, y) = (root(&equal, a), root(&equal, b));
                // a test looks for rows in which it is not so
                if x != y && alike && (*sign == "=" || noted.test && *sign == "<>") {
                    equal.insert(x, y);
                }
                let number = [a, b].iter().all(|c| matches!(class(kind(c)), Class::Int | Class::Float));
                // `ordered_at::date = day`: the SQL says itself how one becomes the other
                let cast = |term: &Term, from: Col, to: Col| {
                    let name = column_name(from);
                    let bare = |w: &Way| {
                        [&name, &format!("CAST({name} AS "), &format!("TRY_CAST({name} AS ")]
                            .iter()
                            .any(|s| w.sql.starts_with(*s))
                    };
                    let own = ways(term).into_iter().filter(|w| w.from == [from] && (number || w.sql != name));
                    own.map(|w| Link { from, to: vec![to], number: number && bare(&w), how: w.sql, gives: HashMap::new() })
                        .collect::<Vec<Link>>()
                };
                let made = if alike { vec![] } else { [cast(left, a, b), cast(right, b, a)].concat() };
                let (a, b) = (root(&same, a), root(&same, b));
                if a != b && alike {
                    same.insert(a, b);
                } else if a != b && ["=", "<>"].contains(sign) && !made.is_empty() {
                    links.extend(made);
                } else if a != b && ["=", "<>"].contains(sign) {
                    // `id::varchar = id_text`
                    let (from, to) = if class(kind(&a)) == Class::Text { (b, a) } else { (a, b) };
                    let text = if class(kind(&to)) == Class::Text { "::varchar" } else { "" };
                    let how = format!("{}{text}", column_name(from));
                    links.push(Link { from, to: vec![to], how, number, gives: HashMap::new() });
                }
            }
        }

        // what the columns are compared with
        let mut constants: Vec<Said> = vec![];
        for noted in &notes {
            if let Note::Compared { left, sign, right } = &noted.note {
                for (term, other) in
                    [(left, right), (right, left)].into_iter().filter(|(a, b)| !here(a).is_empty() && b.settled())
                {
                    let tables: BTreeSet<usize> = other.from.iter().filter_map(fixed).collect();
                    let said =
                        |value: String, rank: u8| Said { term, sign, test: noted.test, value, part: !tables.is_empty(), rank };
                    for (value, rank) in other.sql.iter().filter_map(|e| Some((sql(e)?, origin.rank(e)))) {
                        match tables.first() {
                            None => constants.push(said(value, rank)),
                            Some(node) if tables.len() == 1 => constants.extend(
                                (1..=FEW).map(|i| said(format!("select {value} from sin.some{node} where _sin_r = {i}"), rank)),
                            ),
                            _ => {}
                        }
                    }
                }
            }
        }
        let values = ask(engine, &constants.iter().map(|c| c.value.clone()).collect::<Vec<_>>());
        let constants: Vec<Said> =
            constants.into_iter().zip(values).filter_map(|(said, value)| Some(Said { value: value?, ..said })).collect();

        // a first trial: what do texts have to look like, and what makes `lower(status)` become 'paid'?
        let mut tried: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        let mut applied: BTreeMap<Col, Vec<Way>> = BTreeMap::new();
        let mut hints: BTreeMap<Col, Hints> = watched.iter().map(|c| (*c, Hints::default())).collect();
        let mut add = |c: Col, values: Vec<String>| {
            let list = tried.entry(c).or_default();
            values.into_iter().for_each(|v| {
                if !list.contains(&v) {
                    list.push(v)
                }
            });
        };
        for noted in &notes {
            let Note::Applied { whole, .. } = &noted.note else { continue };
            for e in &whole.sql {
                if let [c] = own(e)[..] {
                    hints.entry(c).or_default().read(e, "");
                    applied.entry(c).or_default().extend(sql(e).map(|sql| Way { sql, from: vec![c] }));
                }
            }
        }
        let mut put: Vec<bool> = vec![];
        for Said { term, value, .. } in &constants {
            let from = whose(term);
            let mut own = Hints::default();
            term.sql.iter().for_each(|e| own.read(e, ""));
            put.push(own.texts.iter().any(|(_, t)| t == value));
            for c in from.iter().filter(|_| from.len() < 7) {
                add(*c, if term.copy.is_empty() { own.back(value, class(kind(c)), when) } else { vec![value.clone()] });
            }
        }
        hints.values_mut().for_each(Hints::tidy);
        for c in applied.keys().filter(|c| class(kind(c)) == Class::Text) {
            let days = hints[c].dates(engine).into_iter().map(|d| d.1);
            add(*c, SHAPES.map(str::to_string).into_iter().chain(days).chain(hints[c].pieces()).collect());
        }
        fields.all().filter(|f| class(kind(f)) == Class::Text).for_each(|f| add(f, SHAPES.map(str::to_string).to_vec()));
        watched.iter().for_each(|c| add(*c, vec![]));
        let rows = lay(engine, &tried, kind, &fields)?;
        let derived: Vec<(usize, Way)> = constants
            .iter()
            .enumerate()
            .filter(|(_, c)| c.term.copy.is_empty())
            .flat_map(|(i, c)| ways(c.term).into_iter().map(move |w| (i, w)))
            .collect();
        let all: Vec<&Way> = applied.values().flatten().chain(derived.iter().map(|d| &d.1)).collect();
        let answers = results(engine, &all, &rows);
        let (shaping, solving) = answers.split_at(applied.values().map(Vec::len).sum());

        let mut said: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        let mut ranks: HashMap<(Col, String), u8> = HashMap::new();
        let mut known: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        let mut plain: HashSet<(Col, String)> = HashSet::new();
        let mut listed: HashSet<Col> = HashSet::new();
        let [mut meant, mut shunned]: [HashSet<(Col, String)>; 2] = Default::default();
        for (i, Said { term, sign, test, value, part, rank }) in constants.iter().enumerate() {
            for c in whose(term) {
                let fits = |v: &str| alike(v, value);
                let solved = || {
                    let of = derived.iter().zip(solving).filter(|((n, w), _)| *n == i && w.from == [c]);
                    of.flat_map(|(_, answer)| rows[&c].clone().filter(|r| answer.get(r).and_then(Answer::is).is_some_and(fits)))
                        .min()
                        .map(|r| tried[&c][r - rows[&c].start].clone())
                };
                let (value, sure) = if term.copy.is_empty() {
                    solved().map_or((value.clone(), false), |v| (v, true))
                } else {
                    (value.clone(), true)
                };
                // what nobody can trace may still be something else than a value of this column, as what the SQL itself puts there
                if !sure && class(kind(&c)) == Class::Text && (moment(&value).is_some() || put[i]) {
                    continue;
                }
                said.entry(root(&same, c)).or_default().push(value.clone());
                match (root(&same, c), value.clone()) {
                    one if *sign == "<>" || value.trim().is_empty() => shunned.insert(one),
                    one => meant.insert(one),
                };
                plain.extend((sure && !part).then(|| (root(&same, c), value.clone())));
                ranks.entry((root(&same, c), value.clone())).and_modify(|r| *r = *rank.min(r)).or_insert(*rank);
                if sure && !part && *sign == "=" && (*test || class(kind(&c)) == Class::Text) {
                    known.entry(c).or_default().push(value);
                    listed.extend(test.then_some(c));
                }
            }
        }
        // what only one of two versions talks about comes right behind the most ordinary value
        for (c, list) in &mut said {
            list.sort();
            list.dedup();
            let rank = |v: &String| ranks[&(*c, v.clone())];
            let usual = list.iter().position(|v| rank(v) > 0).map(|i| list.remove(i));
            list.sort_by_key(rank);
            list.splice(0..0, usual);
        }
        // a single value is only what somebody looks for, unless a test says that there is no other
        known.iter_mut().for_each(|(_, v)| {
            v.sort();
            v.dedup();
        });
        known.retain(|c, v| v.len() > 1 || listed.contains(c));
        fit(engine, &mut known, kind);

        let mut shapes: BTreeMap<Col, Shape> = BTreeMap::new();
        let mut at = 0;
        for (c, ways) in &applied {
            let part = &shaping[at..at + ways.len()];
            at += ways.len();
            if class(kind(c)) != Class::Text {
                continue;
            }
            let score = |r: usize| part.iter().filter(|a| a.get(&r).is_some_and(|a| a.is().is_some())).count();
            let own = rows[c].clone();
            let Some(best) = own.clone().max_by_key(|r| (score(*r), std::cmp::Reverse(*r))) else { continue };
            let scored = |v: &str| tried[c].iter().position(|t| t == v).map_or(0, |i| score(own.start + i));
            // a number or a day that the SQL mentions is only one of many, unless any text will do
            let value = &tried[c][best - own.start];
            let usual = SHAPES.iter().find(|s| scored(s) == score(best)).filter(|_| moment(value).is_some());
            let value = usual.map_or(value.as_str(), |s| s);
            let timed = |v: &str| {
                part.iter().any(|a| {
                    tried[c]
                        .iter()
                        .position(|t| t == v)
                        .is_some_and(|i| a.get(&(own.start + i)).and_then(Answer::is).is_some_and(|v| v.contains("10:00")))
                })
            };
            let dated = hints[c].dates(engine).into_iter().find(|d| d.1 == value).map(|d| d.0);
            let shape = match value {
                "a" => continue,
                v if said.get(&root(&same, *c)).is_some_and(|s| s.iter().any(|s| s == v)) => continue,
                "1" if scored("2.5") == score(best) => Shape::Like(Class::Float),
                "1" => Shape::Like(Class::Int),
                "2.5" => Shape::Like(Class::Float),
                "2026-03-01" if !timed(SHAPES[4]) => Shape::Like(Class::Date),
                "2026-03-01" | "2026-03-01 10:00:00" => Shape::Like(Class::Time),
                v => dated.map_or_else(|| Shape::Such(v.to_string()), Shape::Dated),
            };
            shapes.insert(*c, shape);
        }

        let mut pools: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        for c in &watched {
            let said = said.get(&root(&same, *c)).map_or(&[][..], Vec::as_slice);
            let pool = match shapes.get(c) {
                None => {
                    let mut pool = pool(class(kind(c)), kind(c), said, when);
                    // `nullif(name, 'n/a')` and `status <> 'gone'` say what an ordinary row does not have
                    let one = |v: &String| (root(&same, *c), v.clone());
                    let usual = |v: &String| !shunned.contains(&one(v)) || meant.contains(&one(v));
                    if let Some(i) = pool.iter().position(usual).filter(|_| class(kind(c)) == Class::Text) {
                        pool[..=i].rotate_right(1);
                    }
                    pool
                }
                Some(Shape::Like(class)) => {
                    // `case when score = '-' then 0 else score::int end` means a text among the numbers
                    let own = |v: &&String| moment(v).is_none() && plain.contains(&(root(&same, *c), v.to_string()));
                    let other = said.iter().filter(own).cloned();
                    pool(*class, "", said, when).into_iter().chain(other).collect()
                }
                Some(Shape::Such(value)) => vec![value.clone()].into_iter().chain(said.iter().cloned()).collect(),
                Some(Shape::Dated(way)) => dated(engine, &pool(Class::Time, "", said, when), way),
            };
            let more = origin.units.get(c).filter(|_| matches!(class(kind(c)), Class::Int | Class::Float));
            // two versions can differ only in how they round, and that shows in a number that a DOUBLE cannot hold
            let inexact = compared && class(kind(c)) == Class::Float;
            let more = more.into_iter().flat_map(|n| [*n, 2 * n]).map(|n| n.to_string());
            let more: Vec<String> = more.chain(inexact.then(|| "1.1".to_string())).collect();
            let pool = pool.iter().cloned().chain(more.into_iter().filter(|v| !pool.contains(v))).collect();
            pools.insert(*c, pool);
        }
        fit(engine, &mut pools, kind);
        let around: BTreeSet<Col> = fields.all().map(|f| fields.around(f)).collect();
        for c in &around {
            let whole = fields.texts(*c, &pools);
            pools.insert(*c, whole);
        }

        for noted in &notes {
            let Note::Applied { whole, .. } = &noted.note else { continue };
            for (c, value) in whole.sql.iter().flat_map(glued) {
                // a table that always contains the same has no such pool
                let Some(pool) = pools.get_mut(&c).filter(|_| matches!(class(kind(&c)), Class::Int | Class::Float)) else {
                    continue;
                };
                let value = value.to_string();
                if !pool.iter().any(|v| alike(v, &value)) {
                    pool.push(value);
                }
            }
        }

        // where an expression is on the other side of what it is compared with
        let mut axes: Vec<(Way, Col, Axis)> = vec![];
        for noted in &notes {
            let Note::Compared { left, sign, right } = &noted.note else { continue };
            let (a, b) = (ways(left), ways(right));
            for i in 0..if a.is_empty() || b.is_empty() { 0 } else { a.len().max(b.len()) } {
                let (a, b) = (&a[i % a.len()], &b[i % b.len()]);
                let from: BTreeSet<Col> = a.from.iter().chain(&b.from).copied().collect();
                // the values next to a column's own limit are there already, and those that a row of another table fits as well
                let bare = |way: &Way| way.from.iter().all(|c| way.sql == column_name(*c));
                let joins = ["=", "<>"].contains(sign) && !a.from.is_empty() && !b.from.is_empty();
                if from.len() > 3 || bare(a) && bare(b) || joins && from.iter().map(|c| c.0).collect::<BTreeSet<_>>().len() > 1 {
                    continue;
                }
                for c in from.iter().filter(|c| c.0 != INSIDE).copied() {
                    let scale = match shapes.get(&c) {
                        Some(Shape::Like(class)) => Scale::of(*class, ""),
                        Some(_) => None,
                        None => Scale::of(class(kind(&c)), kind(&c)),
                    };
                    // a number that does not fit into the column is on no side
                    let sql = format!(
                        "case when {2} is null then null when ({0}) < ({1}) then -1 when ({0}) > ({1}) then 1 when ({0}) = ({1}) then 0 end",
                        a.sql,
                        b.sql,
                        column_name(c)
                    );
                    let new = axes.len() < AXES && !axes.iter().any(|x| x.0.sql == sql);
                    let axis = scale.and_then(|scale| Axis::new(scale, &pools[&c])).filter(|_| new);
                    axes.extend(axis.map(|axis| (Way { sql, from: from.iter().copied().collect() }, c, axis)));
                }
            }
        }
        while axes.iter().any(|x| !x.2.asked.is_empty()) {
            let mut values: BTreeMap<Col, Vec<String>> =
                pools.iter().map(|(c, pool)| (*c, pool.first().cloned().into_iter().collect())).collect();
            let mut places = vec![];
            for (_, c, axis) in &axes {
                let list = values.get_mut(c).unwrap();
                places.push(list.len());
                list.extend(axis.values());
            }
            let rows = lay(engine, &values, kind, &fields)?;
            let answers = results(engine, &axes.iter().map(|x| &x.0).collect::<Vec<_>>(), &rows);
            for (((_, c, axis), at), answer) in axes.iter_mut().zip(places).zip(answers) {
                let from = rows[c].start + at;
                let side = |i: usize| answer.get(&(from + i)).and_then(Answer::is).and_then(|side| side.parse().ok());
                axis.answer((0..axis.asked.len()).map(side).collect());
            }
        }
        let mut edges: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        axes.iter().for_each(|(_, c, axis)| edges.entry(*c).or_default().extend(axis.edges()));
        fit(engine, &mut edges, kind);
        let mut turns: HashSet<(Col, String)> = HashSet::new();
        for (c, edges) in edges {
            let pool = pools.get_mut(&c).unwrap();
            for value in edges {
                let known = pool.iter().find(|v| alike(v, &value)).cloned();
                if known.is_none() {
                    pool.push(value.clone());
                }
                turns.insert((c, known.unwrap_or(value)));
            }
        }

        // a second trial: what do the expressions make of these values, and of those that hardly any row has?
        let mut goals: Vec<(Way, Option<Way>)> = vec![];
        for noted in &notes {
            match &noted.note {
                Note::Applied { whole, inner } => {
                    // a single column has got them above
                    for e in whole.sql.iter().filter(|e| (2..4).contains(&own(e).len())) {
                        own(e).into_iter().for_each(|c| hints.entry(c).or_default().read(e, ""));
                    }
                    let inner = ways(inner);
                    goals.extend(ways(whole).into_iter().enumerate().map(|(i, w)| {
                        let inner =
                            inner.get(i % inner.len().max(1)).map(|inner| Way { sql: inner.sql.clone(), from: w.from.clone() });
                        (w, inner)
                    }));
                }
                Note::Compared { left, sign, right }
                    if here(left).is_empty() != here(right).is_empty()
                        || here(left).len() == 1 && here(left) == here(right) && !(left.plain() && right.plain()) =>
                {
                    let mut from = [here(left), here(right)].concat();
                    from.dedup();
                    for c in from.iter().filter(|_| from.len() < 4) {
                        left.sql.iter().chain(&right.sql).for_each(|e| hints.entry(*c).or_default().read(e, ""));
                    }
                    let (a, b) = (ways(left), ways(right));
                    goals.extend((0..if b.is_empty() { 0 } else { a.len() }).map(|i| {
                        (Way { sql: format!("({}) {sign} ({})", a[i].sql, b[i % b.len()].sql), from: from.clone() }, None)
                    }));
                    // a sum that is large enough today can be too small tomorrow
                    let added = from.iter().filter(|c| origin.amounts.contains(c));
                    goals.extend(added.map(|c| (Way { sql: column_name(*c), from: vec![*c] }, None)));
                }
                _ => {}
            }
        }
        goals.retain(|g| !g.0.from.is_empty());
        let mut seen = HashSet::new();
        goals.retain(|g| seen.insert(g.0.sql.clone()));
        let mut odd: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        for c in &watched {
            hints.get_mut(c).unwrap().tidy();
            let mut all = hints[c].candidates(engine, kind(c));
            // a text can be a day or a number
            match shapes.get(c) {
                Some(Shape::Like(class)) => all.extend(hints[c].candidates(engine, usual_type(*class))),
                Some(Shape::Dated(way)) => {
                    let days = hints[c].candidates(engine, usual_type(Class::Time));
                    all.extend(dated(engine, &days, way));
                }
                _ => {}
            }
            // in a JSON text, a number can also be written as a text
            if c.0 == INSIDE && class(kind(c)) == Class::Text {
                all.extend(pools[c].iter().filter(|v| v.parse::<f64>().is_ok()).map(|v| format!("\"{v}\"")));
            }
            odd.insert(*c, all);
        }
        fit(engine, &mut odd, kind);
        let first: BTreeMap<Col, usize> = pools.iter().map(|(c, p)| (*c, p.len())).collect();
        let both: BTreeMap<Col, Vec<String>> = pools
            .iter()
            .map(|(c, p)| (*c, p.iter().chain(odd.get(c).into_iter().flatten().filter(|v| !p.contains(v))).cloned().collect()))
            .collect();
        let rows = lay(engine, &both, kind, &fields)?;
        // 1 is written 1.0 where that is a DOUBLE, and what does not fit there gets a mark
        let typed = |link: &Link| match (kind(&link.to[0]), &link.how) {
            (own, how) if matches!(class(own), Class::Int | Class::Float | Class::Date | Class::Time) => {
                let cast = format!("try_cast(({how}) as {own})");
                format!("case when ({how}) = {cast} then {cast}::varchar else chr(1) || ({how})::varchar end")
            }
            (_, how) => how.clone(),
        };
        let hows: Vec<Way> = links.iter().map(|l| Way { sql: typed(l), from: vec![l.from] }).collect();
        let all: Vec<&Way> = goals.iter().flat_map(|(w, i)| [Some(w), i.as_ref()]).flatten().chain(&hows).collect();
        let mut answers = results(engine, &all, &rows).into_iter();
        let mut trials: Vec<Trial> = vec![];
        for (way, inner) in &goals {
            let (whole, inner) = (answers.next().unwrap(), inner.as_ref().map(|_| answers.next().unwrap()));
            trials.push(Trial { from: way.from.clone(), whole, inner });
        }
        let place = |r: usize| {
            rows.iter().find(|(_, range)| range.contains(&r)).map(|(c, range)| (*c, both[c][r - range.start].clone())).unwrap()
        };
        let odd = both.iter().flat_map(|(c, all)| all[first[c]..].iter().map(|v| (*c, v.clone()))).collect();
        // a text that is no number stops the run, as it should; a number that does not fit is worth a word
        let mut strict: Vec<Strict> = vec![];
        let mut unfit: HashSet<usize> = HashSet::new();
        for (trial, (way, _)) in trials.iter().zip(&goals) {
            let mut stops: Vec<usize> = trial.whole.iter().filter(|(_, a)| **a == Answer::Stops).map(|(r, _)| *r).collect();
            stops.retain(|r| class(kind(&place(*r).0)) == Class::Text);
            // the most ordinary text first: only if that one goes through, another one is worth to be shown
            stops.sort_by_key(|r| (place(*r).1 != "a", *r));
            for r in &stops {
                let (c, value) = place(*r);
                if !strict.iter().any(|s| s.column == fields.around(c)) {
                    let again = engine.ask(&format!("select ({})::varchar as v from sin.trials where i = {r}", way.sql));
                    let said = again.err().and_then(|said| said.lines().next().map(str::to_string));
                    strict.extend(said.map(|said| Strict { column: fields.around(c), value, said }));
                }
            }
            unfit.extend(stops);
        }
        trials.iter_mut().for_each(|t| t.whole.retain(|r, _| !unfit.contains(r)));
        let mut texts: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        for (c, value) in unfit.iter().map(|r| place(*r)).filter(|(c, _)| c.0 != INSIDE) {
            texts.entry(c).or_default().push(value);
        }
        texts.values_mut().for_each(|all| all.sort());
        let usual: HashSet<usize> = pools.iter().flat_map(|(c, p)| rows[c].start..rows[c].start + p.len()).collect();
        // the days and the moments among the values
        let days = |c: &Col| both[c].iter().map(|v| moment(v).filter(|_| day_number(v).is_some())).collect::<Vec<Option<f64>>>();
        for row in cover(&trials, &rows, usual, days) {
            let (c, value) = place(row);
            // the fields of one text come together with the first values of the others, so what a condition lets through is the first
            let first = c.0 == INSIDE && trials.iter().any(|t| t.whole.get(&row).and_then(Answer::is) == Some("true"));
            let pool = pools.get_mut(&c).unwrap();
            pool.insert(if first { 0 } else { pool.len() }, value);
        }
        // what a link gives comes first: these are the values with which a partner is found
        for (link, answer) in links.iter_mut().zip(answers) {
            let fits = link.learn(&both[&link.from], &rows[&link.from], &answer);
            let first: Vec<String> =
                pools[&link.from].iter().filter_map(|v| link.gives.get(v)).filter(|v| fits.contains(*v)).cloned().collect();
            let family: BTreeSet<Col> = link.to.iter().map(|t| root(&same, *t)).collect();
            for (_, pool) in pools.iter_mut().filter(|(c, _)| family.contains(&root(&same, **c))) {
                let mut seen = HashSet::new();
                *pool = first.iter().take(6).chain(pool.iter()).filter(|v| seen.insert(v.to_string())).cloned().collect();
            }
        }
        // and by then the first table has values that another link has put there
        let mut more: BTreeMap<Col, Vec<String>> = BTreeMap::new();
        for from in links.iter().map(|l| l.from).filter(|c| c.0 != INSIDE && !around.contains(c)) {
            let new: Vec<String> = pools[&from].iter().filter(|v| !both[&from].contains(v)).cloned().collect();
            more.extend((!new.is_empty()).then_some((from, new)));
        }
        if !more.is_empty() {
            let rows = lay(engine, &more, kind, &fields)?;
            for (link, answer) in links.iter_mut().zip(results(engine, &hows.iter().collect::<Vec<_>>(), &rows)) {
                more.get(&link.from).map(|new| link.learn(new, &rows[&link.from], &answer));
            }
        }
        for c in &around {
            let mut whole = fields.texts(*c, &pools);
            let own = &pools[c];
            // what a goal asked of the text as a whole
            whole.extend(
                own.iter()
                    .filter(|v| both[c].iter().position(|b| b == *v) >= Some(first[c]) && !whole.contains(v))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            pools.insert(*c, whole);
        }
        pools.retain(|c, _| c.0 != INSIDE);
        known.retain(|c, _| c.0 != INSIDE);
        links.retain(|l| l.from.0 != INSIDE && l.to.iter().all(|t| t.0 != INSIDE));
        // columns that decide nothing: a value of its own for each, so that one that takes the place of another is seen
        let plain = When { clock: when.clock, ..When::default() };
        for (t, columns) in tables.iter().enumerate() {
            for (c, column) in columns.iter().enumerate() {
                let own = match class(&column.kind) {
                    Class::Int | Class::Float => {
                        let unit = origin.units.get(&(t, c)).map(|n| *n as usize);
                        [Some(c + 1), Some(0), Some(c + 2), Some(c + 3), unit].iter().flatten().map(|n| n.to_string()).collect()
                    }
                    Class::Text => [column.name.to_ascii_lowercase().as_str(), "a", "b", "c"].map(str::to_string).to_vec(),
                    Class::Date => pool(Class::Date, "", &[], &plain)
                        .iter()
                        .filter_map(|v| day_number(v))
                        .map(|d| day_text(d - c as i64))
                        .collect(),
                    Class::Time => pool(Class::Time, "", &[], &plain)
                        .iter()
                        .filter_map(|v| moment(v))
                        .map(|s| time_text(s as i64 - c as i64 * 86_400))
                        .collect(),
                    other => {
                        let mut few = pool(other, &column.kind, &[], &plain);
                        let n = few.len().max(1);
                        few.rotate_left(c % n);
                        few
                    }
                };
                pools.entry((t, c)).or_insert(own);
            }
        }
        fit(engine, &mut pools, kind);
        links.retain(|l| !l.gives.is_empty());
        Ok(Values { pools, known, links, strict, unfit: texts, edges: turns, odd, same, equal })
    }
}

/// Makes a table with a row for each value of each column. In all the other columns, the row has the first of theirs.
fn lay<'k>(
    engine: &mut Engine,
    values: &BTreeMap<Col, Vec<String>>,
    kind: impl Fn(&Col) -> &'k str,
    fields: &Fields,
) -> Res<BTreeMap<Col, Range<usize>>> {
    let (mut rows, mut cells, mut at) = (BTreeMap::new(), String::new(), 0);
    for (c, list) in values {
        rows.insert(*c, at..at + list.len());
        at += list.len();
    }
    let first = |f: Col| values[&f].first().map(String::as_str);
    for (c, list) in values.iter().filter(|(c, _)| c.0 != INSIDE) {
        let cell = |v: &String| cast(v, kind(c), "try_cast");
        let mut own: Vec<(usize, String)> = rows[c].clone().zip(list.iter().map(cell)).collect();
        let inside = fields.of(*c);
        for f in &inside {
            own.extend(
                rows[f]
                    .clone()
                    .zip(&values[f])
                    .map(|(r, v)| (r, cell(&fields.text(*c, |g| if g == *f { Some(v) } else { first(g) })))),
            );
        }
        let usual = if inside.is_empty() {
            list.first().map_or(format!("null::{}", kind(c)), cell)
        } else {
            cell(&fields.text(*c, first))
        };
        let when: String = own.iter().map(|(r, cell)| format!(" when {r} then {cell}")).collect();
        cells +=
            &format!(", {} as {}", if own.len() < 2 { usual } else { format!("case i{when} else {usual} end") }, column_name(*c));
    }
    engine
        .ask(&format!("create or replace table sin.trials as select i::int as i{cells} from range({}) r(i)", at.max(1)))
        .map(|_| rows)
}

/// What becomes of the values of its columns in each expression. Nothing for an expression that DuckDB does not take.
fn results(engine: &mut Engine, ways: &[&Way], rows: &BTreeMap<Col, Range<usize>>) -> Answers {
    let part = |(k, way): (usize, &&Way)| {
        let own: Vec<String> =
            way.from.iter().filter_map(|c| rows.get(c)).map(|r| format!("i >= {} and i < {}", r.start, r.end)).collect();
        (!own.is_empty()).then(|| {
            format!(
                "select {k} as k, any_value(t) as t, list(i) as i, list(v) as v, list(n) as n from (select i, try(typeof({sql})) as t, try({sql})::varchar as v, try(({sql}) is null) as n from sin.trials where {}) q",
                own.join(" or "),
                sql = way.sql,
            )
        })
    };
    let (mut found, mut answers) = (vec![], vec![HashMap::new(); ways.len()]);
    gather(engine, &ways.iter().enumerate().filter_map(part).collect::<Vec<_>>(), &mut found);
    for row in &found {
        let all = |key: &str| row[key].as_array().into_iter().flatten();
        let kind = class(row["t"].as_str().unwrap_or_default());
        let answer = |v: &Value, null: &Value| match v.as_str() {
            Some(v) => Answer::Is(v.to_string(), kind),
            None if null == true => Answer::Null,
            None => Answer::Stops,
        };
        answers[row["k"].as_u64().unwrap_or_default() as usize] = all("i")
            .zip(all("v").zip(all("n")))
            .map(|(i, (v, n))| (i.as_u64().unwrap_or_default() as usize, answer(v, n)))
            .collect();
    }
    answers
}

/// Leaves the values that fit into their types, in the way DuckDB writes them.
fn fit<'k>(engine: &mut Engine, pools: &mut BTreeMap<Col, Vec<String>>, kind: impl Fn(&Col) -> &'k str) {
    let cells = |(c, values): (&Col, &Vec<String>)| {
        // what is made of parts stays JSON
        let back = |cell: String| {
            if nested(kind(c)) { format!("to_json({cell})::varchar") } else { format!("try_cast({cell} as varchar)") }
        };
        let cells: Vec<String> = values.iter().map(|v| back(cast(v, kind(c), "try_cast"))).collect();
        format!("[{}]::varchar[]", cells.join(", "))
    };
    let parts: Vec<String> = pools.iter().enumerate().map(|(k, p)| format!("select {k} as k, {} as v", cells(p))).collect();
    let mut rows = vec![];
    gather(engine, &parts, &mut rows);
    let mut fitted: HashMap<usize, Vec<String>> = HashMap::new();
    for row in &rows {
        let mut seen = HashSet::new();
        let made = pools.keys().nth(row["k"].as_u64().unwrap_or_default() as usize).is_some_and(|c| nested(kind(c)));
        let values = row["v"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|v| if made { brief(v) } else { v.to_string() })
            .filter(|v| seen.insert(v.clone()));
        fitted.insert(row["k"].as_u64().unwrap_or_default() as usize, values.collect());
    }
    pools.values_mut().enumerate().for_each(|(k, pool)| *pool = fitted.remove(&k).unwrap_or_default());
}

/// Can it contain a text that does not fit into what the SQL makes of it?
pub fn textual(kind: &str) -> bool {
    class(kind) == Class::Text || kind.eq_ignore_ascii_case("json") || nested(kind)
}

/// Does DuckDB complain about a text that is no number, no day or the like?
pub fn garbage(said: &str) -> bool {
    ["Conversion Error", "Malformed JSON", "Could not parse", "Failed to cast"].iter().any(|s| said.contains(s))
}

/// Moments in the format in which the SQL reads them.
fn dated(engine: &mut Engine, moments: &[String], way: &str) -> Vec<String> {
    let texts: Vec<String> = moments.iter().map(|d| format!("strftime(timestamp {}, {})", text(d), text(way))).collect();
    ask(engine, &texts).into_iter().flatten().collect()
}

fn usual_type(class: Class) -> &'static str {
    match class {
        Class::Int => "BIGINT",
        Class::Float => "DOUBLE",
        Class::Date => "DATE",
        _ => "TIMESTAMP",
    }
}

/// The days on which the SQL runs, and the seconds of the intervals in it.
#[derive(Clone, Default)]
pub struct When {
    pub clock: Clock,
    pub spans: Vec<i64>,
}

impl When {
    /// So many days before today.
    pub fn day(&self, back: i64) -> String {
        day_text(day_number(self.clock.today).unwrap() - back)
    }
}

/// The ordinary values of a column, and those around what it is compared with.
pub fn pool(class: Class, kind: &str, said: &[String], when: &When) -> Vec<String> {
    let day = |back: i64| when.day(back);
    let mut pool: Vec<String> = vec![];
    match class {
        Class::Int | Class::Float => {
            // each number that the SQL mentions, its neighbours in the last digit, and the middle between two of them
            let numbers: Vec<(f64, i32)> = (said.iter())
                .filter_map(|v| Some((v.parse::<f64>().ok()?, v.split_once('.').map_or(0, |(_, digits)| digits.len() as i32))))
                .filter(|(v, _)| v.abs() < 1e15)
                .collect();
            let mut near: Vec<f64> =
                numbers.iter().flat_map(|(v, digits)| [*v, v + 0.1f64.powi(*digits), v - 0.1f64.powi(*digits)]).collect();
            let mut sorted: Vec<f64> = numbers.iter().map(|n| n.0).collect();
            sorted.sort_by(f64::total_cmp);
            near.extend(sorted.windows(2).filter(|w| w[0] < w[1]).map(|w| f64::midpoint(w[0], w[1])));
            // two rows can add up to a third
            let usual = if class == Class::Int { [1.0, 2.0, 3.0, 0.0] } else { [1.0, 2.5, 5.0, 0.0] };
            let all = usual.iter().chain(&near).map(|v| (v * 1e9).round() / 1e9);
            pool.extend(all.filter(|v| class == Class::Float || v.fract() == 0.0).map(|v| v.to_string()));
        }
        Class::Text => pool.extend(said.iter().cloned().chain(PLAIN.map(str::to_string))),
        Class::Bool => pool.extend(["true", "false"].map(str::to_string)),
        Class::Date | Class::Time => {
            // `'2026-01'` and `2026` are the first day of something
            let first = |v: &String| {
                day_number(v).or_else(|| day_number(&format!("{v}-01")).or_else(|| day_number(&format!("{v}-01-01"))))
            };
            let days: Vec<i64> = said.iter().filter_map(first).collect();
            // around the ordinary value: a little later, a day later and earlier, and as far back as the SQL looks
            let numbers = said.iter().filter_map(|v| v.parse::<i64>().ok()).filter(|n| (1..400).contains(n)).map(|n| n * 86_400);
            let mut spans: Vec<i64> = when.spans.iter().copied().chain(numbers).filter(|s| *s > 0).collect();
            spans.sort_unstable();
            spans.dedup();
            if class == Class::Date {
                let back =
                    spans.iter().map(|s| s / 86_400).filter(|s| *s > 0).flat_map(|s| [s, s + 1, s - 1]).map(|s| day(1 + s));
                pool = [1, 0, 2]
                    .map(day)
                    .into_iter()
                    .chain(days.iter().flat_map(|d| [*d, d + 1, d - 1]).map(day_text))
                    .chain(back)
                    .collect();
            } else {
                // yesterday morning, that evening, this morning, the day before, and midnight
                let usual = day_number(&day(1)).unwrap() * 86_400 + 36_000;
                let back = spans
                    .iter()
                    .flat_map(|s| [Some(*s), Some(s + 1), Some(s - 1), (*s >= 86_400).then_some(s + 86_400)])
                    .flatten();
                pool.extend([0, -48_600, -86_400, 86_400, -50_400].map(|s| time_text(usual - s)));
                // the last second of a day is not over at 23:59:59
                let parts = said.iter().filter(|v| v.as_bytes().get(19) == Some(&b'.')).cloned();
                pool.extend(parts.chain(said.iter().filter(|v| v.ends_with(" 23:59:59")).map(|v| format!("{v}.5"))));
                let exact = said
                    .iter()
                    .filter(|v| v.len() > 10)
                    .filter_map(|v| moment(v))
                    .flat_map(|s| [s as i64, s as i64 + 1, s as i64 - 1]);
                // a day that a moment is compared with is the moment at which it begins
                let days = days
                    .into_iter()
                    .flat_map(|d| [d * 86_400 + 36_000, d * 86_400, (d + 1) * 86_400 + 36_000, (d - 1) * 86_400 + 36_000]);
                pool.extend(exact.chain(days).map(time_text));
                pool.extend(back.map(|s| time_text(usual - s)));
            }
        }
        _ if nested(kind) => pool.extend([0, 1].map(|i| sample(kind, i).to_string())),
        Class::List => {
            let of = &kind[..kind.rfind('[').unwrap_or(0)];
            let one = self::pool(self::class(of), of, &[], when);
            pool.extend(
                one.first()
                    .map(|v| format!("[{v}]"))
                    .into_iter()
                    .chain(one.get(1).map(|v| format!("[{}, {v}]", one[0])))
                    .chain(["[]".to_string()]),
            );
        }
        Class::Other => match kind.split('(').next().unwrap_or("").to_ascii_lowercase().as_str() {
            "enum" => {
                let list = Sql::new(&kind[4..]);
                pool.extend((0..list.tokens.len()).filter(|i| list.kind(*i) == Some(Kind::Text)).map(|i| unquote(list.raw(i))));
            }
            "uuid" => pool.extend((1..4).map(|i| format!("00000000-0000-0000-0000-00000000000{i}"))),
            "time" => pool.extend(["10:00:00", "11:00:00"].map(str::to_string)),
            "interval" => pool.extend(["1 day", "2 days"].map(str::to_string)),
            "json" => pool.extend(["{}", "{\"a\": 1}"].map(str::to_string)),
            "blob" => pool.extend(["a", "b"].map(str::to_string)),
            _ => {}
        },
    }
    pool
}

/// The `i`-th value after this one, if the type has room for it: a day goes back, and a text gets a number.
pub fn further(value: &str, kind: &str, i: usize) -> Option<String> {
    let n = i as i64;
    let month = |v: &str| v.split_once('-').and_then(|(y, m)| Some(y.parse::<i64>().ok()? * 12 + m.parse::<i64>().ok()? - 1 - n));
    match class(kind) {
        Class::Int | Class::Float => {
            let digits: Vec<i32> = kind.split(['(', ',', ')']).skip(1).filter_map(|d| d.trim().parse().ok()).collect();
            let room = if let [all, behind] = digits[..] { 10f64.powi(all - behind) } else { f64::MAX };
            value.parse::<f64>().ok().map(|v| v + i as f64).filter(|v| *v < room).map(|v| v.to_string())
        }
        Class::Text | Class::Date | Class::Time => match day_number(value) {
            Some(day) => Some(day_text(day - n) + &value[10..]),
            // `infinity`, or a day after the year 9999
            None if class(kind) != Class::Text => None,
            None if day_number(&format!("{value}-01")).is_some() => {
                month(value).map(|m| format!("{:04}-{:02}", m / 12, m % 12 + 1))
            }
            None => value.parse::<i64>().map(|v| (v + n).to_string()).ok().or_else(|| {
                let end = value.char_indices().rfind(|(_, c)| c.is_alphanumeric()).map(|(at, c)| at + c.len_utf8())?;
                Some(format!("{}{i}{}", &value[..end], &value[end..]))
            }),
        },
        _ => None,
    }
}

/// Days since 1970-01-01, after Howard Hinnant's `days_from_civil`.
pub fn day_number(text: &str) -> Option<i64> {
    let mut parts = text.get(..10)?.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let (y, mp) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let yoe = y.rem_euclid(400);
    let day = y.div_euclid(400) * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 719_469;
    (day_text(day) == text[..10]).then_some(day)
}

pub fn day_text(day: i64) -> String {
    let (era, doe) = ((day + 719_468).div_euclid(146_097), (day + 719_468).rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{month:02}-{:02}", yoe + era * 400 + i64::from(month <= 2), doy - (153 * mp + 2) / 5 + 1)
}

/// `3 days` in seconds.
pub fn seconds(text: &str) -> Option<f64> {
    let (n, unit) = text.trim().split_once(' ')?;
    let each = [
        ("sec", 1.0),
        ("min", 60.0),
        ("hour", 3600.0),
        ("day", 86_400.0),
        ("week", 604_800.0),
        ("mon", 2_678_400.0),
        ("quarter", 7_948_800.0),
        ("year", 31_536_000.0),
    ];
    each.iter().find(|(u, _)| unit.trim().to_ascii_lowercase().starts_with(u)).and_then(|(_, s)| Some(n.parse::<f64>().ok()? * s))
}

/// The seconds of each interval in the SQL: `interval 3 day`, `interval '3 days'`, `interval (-3) day`.
pub fn intervals(sql: &Sql) -> Vec<i64> {
    let n = sql.tokens.len();
    let one = |i: usize| {
        let at = (i + 1..n.min(i + 4)).find(|j| matches!(sql.kind(*j), Some(Kind::Number | Kind::Text)))?;
        let said = if sql.kind(at) == Some(Kind::Text) { unquote(sql.raw(at)) } else { sql.raw(at).to_string() };
        let unit = sql.low(if sql.is(at + 1, ")") { at + 2 } else { at + 1 });
        seconds(&if said.contains(' ') { said } else { format!("{said} {unit}") }).map(|s| s.abs() as i64)
    };
    (0..n).filter(|i| sql.is(*i, "interval")).filter_map(one).collect()
}

pub fn time_text(seconds: i64) -> String {
    let rest = seconds.rem_euclid(86_400);
    format!("{} {:02}:{:02}:{:02}", day_text(seconds.div_euclid(86_400)), rest / 3600, rest / 60 % 60, rest % 60)
}

/// Are they the same text, number or moment?
pub fn alike(a: &str, b: &str) -> bool {
    a == b || moment(a).zip(moment(b)).is_some_and(|(a, b)| a == b)
}

/// A number, a day or a moment as a number that can be compared; days and moments in seconds.
pub fn moment(text: &str) -> Option<f64> {
    let Some(day) = day_number(text) else { return text.parse().ok() };
    let clock = text.get(11..).unwrap_or("").split(':').map(|p| p.parse::<f64>().unwrap_or(0.0));
    Some(day as f64 * 86_400.0 + clock.zip([3600.0, 60.0, 1.0]).map(|(a, b)| a * b).sum::<f64>())
}

/// A text as a value of its type. One that is made of parts is written as JSON, which DuckDB takes for all but a map.
fn cast(value: &str, kind: &str, how: &str) -> String {
    let value = if kind.to_ascii_uppercase().contains("MAP(") { format!("{how}({} as json)", text(value)) } else { text(value) };
    format!("{how}({value} as {kind})")
}

/// A value as SQL.
pub fn literal(value: &Option<String>, kind: &str) -> String {
    value.as_ref().map_or_else(|| "null".to_string(), |v| cast(v, kind, "cast"))
}
