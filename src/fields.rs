//! Columns with something inside: texts with JSON in them, structs, and lists of these. While values are chosen, every field that the SQL
//! looks for is a column of its own; then the values are put together, as JSON.
use crate::origin::{Col, FIXED, Note, Origin, Term, columns_of};
use crate::rare::measures;
use crate::sql::Sql;
use crate::tree::Tree;
use crate::values::{When, class, pool};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The number of the table that the fields belong to.
pub const INSIDE: usize = FIXED / 2;

/// The way to a field: names, and `[0]` for a place in a list; `[*]` is all of them. `{key}` and `{value}` are a name that nobody knows
/// before, and what stands behind it.
type Path = Vec<String>;

struct Field {
    column: Col,
    path: Path,
    kind: String,
}

#[derive(Default)]
pub struct Fields {
    all: Vec<Field>,
    kinds: BTreeMap<Col, String>, // of the columns that they are in
}

/// Is its value made of parts that have types of their own?
pub fn nested(kind: &str) -> bool {
    let kind = kind.to_ascii_uppercase();
    kind.contains("STRUCT(") || kind.contains("MAP(")
}

/// The type of the elements, if it is a list.
pub fn element(kind: &str) -> Option<&str> {
    kind.ends_with(']').then(|| &kind[..kind.rfind('[').unwrap_or(0)])
}

/// The names and types in `STRUCT(a INTEGER, b VARCHAR[])`.
pub fn members(kind: &str) -> Vec<(String, String)> {
    let sql = Sql::new(kind);
    if element(kind).is_some() || !sql.is(0, "struct") {
        return vec![];
    }
    let end = sql.tokens.len().saturating_sub(1);
    let cuts: Vec<usize> =
        [1].into_iter().chain((2..end).filter(|i| sql.is(*i, ",") && sql.tokens[*i].depth == 1)).chain([end]).collect();
    let one = |w: &[usize]| {
        let (name, a, b) = (w[0] + 1, sql.tokens.get(w[0] + 2)?.a, sql.tokens.get(w[1])?.a);
        Some((crate::sql::name(sql.raw(name)), kind[a..b].trim().to_string()))
    };
    cuts.windows(2).filter_map(one).collect()
}

/// The types of the key and the value in `MAP(VARCHAR, INTEGER)`.
pub fn entry(kind: &str) -> Option<(String, String)> {
    let sql = Sql::new(kind);
    let end = sql.tokens.last().filter(|_| element(kind).is_none() && sql.is(0, "map"))?.a;
    let cut = (2..sql.tokens.len()).find(|i| sql.is(*i, ",") && sql.tokens[*i].depth == 1)?;
    let (start, cut) = (sql.tokens.get(2)?.a, sql.tokens[cut].a);
    Some((kind[start..cut].trim().to_string(), kind[cut + 1..end].trim().to_string()))
}

/// The way with the names as the type writes them, and the type of what lies there. A field of a JSON text is a text.
fn lead(kind: &str, path: &[String]) -> (Path, String) {
    let Some((step, rest)) = path.split_first() else {
        return (vec![], if kind.eq_ignore_ascii_case("json") { "varchar".into() } else { kind.to_string() });
    };
    let inner = element(kind).filter(|_| step.starts_with('[')).map(|of| (step.clone(), of.to_string()));
    let Some((name, inner)) = inner.or_else(|| members(kind).into_iter().find(|m| m.0.eq_ignore_ascii_case(step))) else {
        return (path.to_vec(), "varchar".into());
    };
    let (way, end) = lead(&inner, rest);
    ([vec![name], way].concat(), end)
}

/// The value without the names that have nothing there.
pub fn brief(text: &str) -> String {
    fn cut(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.retain(|_, v| !v.is_null());
                map.values_mut().for_each(cut);
            }
            Value::Array(all) => all.iter_mut().for_each(cut),
            _ => {}
        }
    }
    serde_json::from_str(text).map_or_else(
        |_| text.to_string(),
        |mut value| {
            cut(&mut value);
            value.to_string()
        },
    )
}

/// The `i`-th value of a type that is made of parts.
pub fn sample(kind: &str, i: usize) -> Value {
    let all = members(kind);
    match element(kind) {
        Some(of) => json!([sample(of, i)]),
        None if !all.is_empty() => Value::Object(all.into_iter().map(|(name, kind)| (name, sample(&kind, i))).collect()),
        None if nested(kind) => json!({}),
        None => plain(pool(class(kind), kind, &[], &When::default()).get(i).map(String::as_str)),
    }
}

/// A number, a list or an object as it is, and everything else as a text. A number in quotes is a text as well.
pub fn plain(value: Option<&str>) -> Value {
    let Some(value) = value else { return Value::Null };
    serde_json::from_str::<Value>(value).ok().filter(|v| !v.is_null()).unwrap_or_else(|| json!(value))
}

/// Is it one of the functions that take a field out of a JSON text?
pub fn extracts(function: &str) -> bool {
    ["json_extract", "json_extract_string", "json_value", "json_extract_path", "json_extract_path_text", "->", "->>"]
        .contains(&function)
}

/// The column and the way to the field, if an expression is one.
fn field(e: &Tree) -> Option<(Col, Path)> {
    let constant = |v: &Tree| (v["class"] == "CONSTANT").then_some(v["literal"]["text"].as_str()?.to_string());
    let given = |i: usize| &e["arguments"][i]["expression"];
    let name = e["function_name"].as_str().unwrap_or_default().to_ascii_lowercase();
    let (inner, own): (&Tree, Path) = match (e["class"].as_str()?, e["type"].as_str()?) {
        ("COLUMN_REF", _) => {
            let rest = e["column_names"].list().iter().skip(1).filter_map(|n| n.as_str().map(str::to_string));
            return Some((columns_of(e).into_iter().next()?, rest.collect()));
        }
        ("CAST", _) => (&e["child"], vec![]),
        ("LAMBDA", _) => (&e["lhs"], steps(&constant(&e["expr"])?)),
        ("OPERATOR", "ARRAY_EXTRACT") => {
            let at = constant(&e["children"][1])?;
            (&e["children"][0], vec![at.parse::<usize>().map_or(at, |n| format!("[{}]", n.saturating_sub(1)))])
        }
        ("OPERATOR", "STRUCT_EXTRACT") => (&e["children"][0], vec![constant(&e["children"][1])?]),
        ("FUNCTION", _) if name == "struct_extract" => (given(0), vec![constant(given(1))?]),
        ("FUNCTION", _) if name == "json_keys" => (given(0), vec!["{key}".into()]),
        ("FUNCTION", _) if extracts(&name) => (given(0), steps(&constant(given(1))?)),
        ("FUNCTION", _)
            if ["json", "from_json", "json_transform", "from_json_strict", "json_transform_strict"].contains(&name.as_str()) =>
        {
            (given(0), vec![])
        }
        _ => return None,
    };
    let (column, mut path) = field(inner)?;
    // the first name is as good as any
    if path.last().is_some_and(|last| last.starts_with('{')) && own.len() == 1 && own[0].starts_with('[') {
        return Some((column, path));
    }
    // one of all the elements
    match path.iter().rposition(|step| step == "[*]").filter(|_| own.len() == 1 && own[0].starts_with('[')) {
        Some(all) => path[all].clone_from(&own[0]),
        None => path.extend(own),
    }
    Some((column, path))
}

/// `$.items[0].name`, `$."unit.price"`, `/items/0/name`, `name` or `0`.
fn steps(text: &str) -> Path {
    let one = |part: &str| if part == "*" || part.parse::<usize>().is_ok() { format!("[{part}]") } else { part.to_string() };
    if !text.starts_with(['$', '/']) {
        return vec![one(text)];
    }
    if text == "$.*" {
        return vec!["{value}".into()];
    }
    let (mut parts, mut rest) = (vec![], text.trim_start_matches('$'));
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let until = |text: &str, ends: &[char]| text.find(ends).unwrap_or(text.len());
        rest = match c {
            '.' | '/' | ']' => after,
            '[' if after.starts_with(['"', '\'']) => after,
            '"' | '\'' => {
                let end = until(after, &[c]);
                parts.push(after[..end].to_string());
                after.get(end + 1..).unwrap_or_default()
            }
            '[' => {
                let end = until(after, &[']']);
                parts.push(one(&after[..end]));
                &after[end..]
            }
            _ => {
                let end = until(rest, &['.', '/', '[']);
                parts.push(rest[..end].to_string());
                &rest[end..]
            }
        }
    }
    parts
}

fn put(at: &mut Value, path: &[String], value: Value) {
    let Some((step, rest)) = path.split_first() else { return *at = value };
    let first = at.as_object().and_then(|o| o.iter().next()).map(|(name, inner)| (name.clone(), inner.clone()));
    match step.strip_prefix('[') {
        None if step == "{key}" => {
            let name = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            *at = json!({name: first.map_or_else(|| json!("a"), |f| f.1)});
        }
        None if step == "{value}" => {
            let (name, mut inner) = first.unwrap_or_else(|| ("a".into(), Value::Null));
            put(&mut inner, rest, value);
            *at = json!({name: inner});
        }
        Some(n) => {
            let n = n.trim_end_matches(']').parse::<usize>().unwrap_or(0).min(8);
            if !at.is_array() {
                *at = json!([]);
            }
            let list = at.as_array_mut().unwrap();
            list.resize(list.len().max(n + 1), Value::Null);
            put(&mut list[n], rest, value);
        }
        None => {
            if !at.is_object() {
                *at = json!({});
            }
            put(&mut at[step], rest, value);
        }
    }
}

impl Fields {
    /// The fields that the SQL looks for in these columns, which have these types.
    pub fn find(origin: &Origin, kinds: BTreeMap<Col, String>) -> Fields {
        let mut found: BTreeSet<(Col, Path)> = BTreeSet::new();
        for noted in origin.active() {
            let terms = match &noted.note {
                Note::Compared { left: a, right: b, .. } | Note::Applied { whole: a, inner: b } => vec![a, b],
                Note::Keys(all, _) | Note::Clause(all) => all.iter().collect(),
                Note::Branches(way, _) => vec![way],
            };
            terms.into_iter().flat_map(|t| &t.sql).for_each(|e| look(e, &mut found));
        }
        let mut seen = BTreeSet::new();
        let led = found
            .into_iter()
            .filter(|f| !f.1.is_empty())
            .filter_map(|(c, path)| Some((c, lead(kinds.get(&c)?, &path))))
            .filter(|f| seen.insert(f.clone()));
        let all = led.map(|(column, (path, kind))| Field { column, path, kind }).collect();
        Fields { all, kinds }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn all(&self) -> impl Iterator<Item = Col> {
        (0..self.all.len()).map(|i| (INSIDE, i))
    }

    /// The fields of a column.
    pub fn of(&self, column: Col) -> Vec<Col> {
        self.all().filter(|f| self.all[f.1].column == column).collect()
    }

    /// The column that a field is in.
    pub fn around(&self, c: Col) -> Col {
        if c.0 == INSIDE { self.all[c.1].column } else { c }
    }

    pub fn kind(&self, field: Col) -> &str {
        &self.all[field.1].kind
    }

    fn column(&self, c: Col, path: &Path) -> Col {
        let same = |own: &Path| own.len() == path.len() && own.iter().zip(path).all(|(a, b)| a.eq_ignore_ascii_case(b));
        self.all.iter().position(|f| f.column == c && same(&f.path)).map_or(c, |i| (INSIDE, i))
    }

    /// The columns and fields in an expression.
    pub fn columns(&self, e: &Tree) -> BTreeSet<Col> {
        let mut named = BTreeSet::new();
        look(e, &mut named);
        named.iter().map(|(c, path)| self.column(*c, path)).collect()
    }

    /// The expression, as something that is made of the fields.
    pub fn seen(&self, term: &Term) -> Term {
        let mut seen = term.clone();
        let named: BTreeSet<Col> = term.sql.iter().flat_map(|e| self.columns(e)).collect();
        seen.from.retain(|c| named.contains(c) || self.of(*c).is_empty() || named.iter().all(|n| self.around(*n) != *c));
        seen.from.extend(named);
        if term.copy.is_empty() {
            let copies = term.sql.iter().map(|e| self.copied(e)).collect::<Option<Vec<BTreeSet<Col>>>>();
            seen.copy = copies.unwrap_or_default().into_iter().flatten().collect();
        }
        seen
    }

    /// The fields of which an expression is a copy.
    fn copied(&self, e: &Tree) -> Option<BTreeSet<Col>> {
        let all = |list: &[Tree]| {
            list.iter()
                .filter(|e| e["class"] != "CONSTANT")
                .map(|e| self.copied(e))
                .collect::<Option<Vec<_>>>()
                .map(|all| all.into_iter().flatten().collect())
        };
        match field(e) {
            Some((c, path)) => Some(self.column(c, &path)).filter(|f| f.0 == INSIDE).map(|f| [f].into()),
            None if e["class"] == "CAST" => self.copied(&e["child"]),
            None if e["type"] == "OPERATOR_COALESCE" => all(e["children"].list()),
            None => None,
        }
    }

    /// A text with these fields. One without a value is not there.
    pub fn text<'v>(&self, column: Col, value: impl Fn(Col) -> Option<&'v str>) -> String {
        let mut all = self.of(column);
        all.sort_by_key(|f| self.all[f.1].path.len());
        let mut text = Value::Null;
        for f in all {
            if let Some(value) = value(f) {
                put(&mut text, &self.all[f.1].path, plain(Some(value)));
            }
        }
        if text.is_null() {
            text = if self.kinds.get(&column).is_some_and(|kind| element(kind).is_some()) { json!([]) } else { json!({}) };
        }
        text.to_string()
    }

    /// The ordinary text of a column, but with `null` in one field. In JSON that is something else than a field that is not there.
    fn hollow(&self, f: Col, usual: &str) -> Option<String> {
        let (field, mut text) = (&self.all[f.1], serde_json::from_str(usual).ok()?);
        let named = field.path.iter().all(|step| !step.starts_with(['[', '{']));
        let kind = self.kinds.get(&field.column).filter(|kind| named && !nested(kind) && element(kind).is_none());
        kind.map(|_| put(&mut text, &field.path, Value::Null)).map(|_| text.to_string())
    }

    /// An ordinary text, one in which every field is something else, and those in which one field is, or has nothing, or is not there.
    pub fn texts(&self, column: Col, pools: &BTreeMap<Col, Vec<String>>) -> Vec<String> {
        let own = self.of(column);
        let at = |f: Col, i: usize| pools.get(&f).and_then(|p| p.get(i)).map(String::as_str);
        let with = |f: Col, value: Option<&str>| self.text(column, |g| if g == f { value } else { at(g, 0) });
        let mut all = vec![self.text(column, |f| at(f, 0)), self.text(column, |f| at(f, 1).or(at(f, 0)))];
        for i in 1..own.iter().filter_map(|f| pools.get(f)).map(Vec::len).max().unwrap_or(0).max(2) {
            all.extend(own.iter().filter_map(|f| at(*f, i).map(|v| with(*f, Some(v)))));
            if i == 1 {
                all.extend(own.iter().map(|f| with(*f, None)));
                all.extend(own.iter().filter_map(|f| self.hollow(*f, &all[0])).collect::<Vec<_>>());
            }
        }
        all.push(self.text(column, |_| None));
        let mut seen = BTreeSet::new();
        all.retain(|t| seen.insert(t.clone()));
        all
    }
}

/// Every column in an expression, with the way to the field if one is taken out of it.
fn look(e: &Tree, found: &mut BTreeSet<(Col, Path)>) {
    let given = |i: usize| &e["arguments"][i]["expression"];
    let way = given(1)["literal"]["text"].as_str().filter(|_| e["function_name"].as_str().is_some_and(measures));
    if let Some(((column, path), way)) = field(given(0)).zip(way) {
        found.insert((column, [path, steps(way)].concat()));
        return;
    }
    match field(e) {
        Some(one) => found.extend([one]),
        None => e.parts().for_each(|(_, part)| look(part, found)),
    }
}
