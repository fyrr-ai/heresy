//! ClickHouse: no transaction. A changed row is written once more, as a newer version of itself, and `FINAL` reads the newest ones; what
//! people read is a view on that. A run that broke off is seen by its mark, and the next one builds everything again.

use super::*;
use crate::native::{flat_name, name_parts};
use crate::sql::q;

pub struct Click;

static ABOUT: About = About {
    word: "click",
    title: "ClickHouse",
    program: "clickhouse",
    variable: "CLICKHOUSE",
    memory: "",
    readers: 1,
    backslash: true,
    exact_names: true,
    tables_are_copies: false,
    renames_keys: false,
    endings: &["SimpleState", "OrDefault", "Distinct", "Resample", "ForEach", "ArgMax", "ArgMin", "OrNull", "Tuple", "Merge", "State", "Array", "Null", "Map", "If"],
    functions: include_str!("click.txt"),
    settings: "SET join_use_nulls = 1;\n",
    reserved: "all between distinct end exists false final format global if index interval not over paste prewhere projection sample settings then top totals values",
    beside: &["_v", "_gone"],
    raised: "Exception: ",
    query_end: "\nSETTINGS join_use_nulls = 1",
};

/// `Date` lasts from 1970 to 2149, and what lies outside becomes another day in silence.
const FIRST: &str = "1970-01-01";
const LAST: &str = "2149-06-06";

impl Database for Click {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn run(&self, db: &str, _: bool, script: &str) -> Result<Vec<Value>, String> {
        let mut args = vec!["local", "--multiquery", "--output-format", "JSONEachRow", "--join_use_nulls", "1", "--session_timezone", "UTC", "--output_format_json_quote_64bit_integers", "0"];
        if !db.is_empty() {
            args.extend(["--path", db]);
        }
        crate::engine::answers(&ABOUT, &args, script.to_string())
    }

    fn type_name(&self, ty: Ty) -> &'static str {
        match ty {
            Ty::Int => "Int64",
            Ty::Dec => "Decimal(38, 6)",
            Ty::Bool => "Bool",
            Ty::Date => "Date32",
            Ty::Time => "DateTime64(3, 'UTC')",
            Ty::Text => "String",
            Ty::Float | Ty::Null | Ty::Unknown => "Float64",
        }
    }

    fn list_of(&self, one: &str) -> String {
        format!("Array({one})")
    }

    /// `LowCardinality(Nullable(String))` is a text that may be missing.
    fn bare_type(&self, ty: &str) -> String {
        let mut t = ty.trim();
        loop {
            let low = t.to_lowercase();
            let Some(inside) = ["lowcardinality(", "nullable("].iter().find_map(|w| low.starts_with(w).then_some(w.len())).and_then(|n| t[n..].strip_suffix(')')) else { break };
            t = inside.trim();
        }
        // the state of a sum is a sum
        if let Some(inside) = t.strip_prefix("SimpleAggregateFunction(").and_then(|x| x.strip_suffix(')')).and_then(|x| x.split_once(',')) {
            return self.bare_type(inside.1);
        }
        t.to_string()
    }

    fn family(&self, ty: &str) -> Option<&'static str> {
        family(&self.bare_type(ty))
    }

    fn text(&self, t: &str) -> String {
        format!("'{}'", t.replace('\'', "''").replace('\\', "\\\\"))
    }

    /// It would read 1.2 as a float.
    fn number(&self, n: &str) -> String {
        n.split_once('.').map_or(n.to_string(), |(_, after)| format!("toDecimal128('{n}', {})", after.len()))
    }

    fn day(&self, d: &str) -> String {
        format!("toDate32('{d}')")
    }

    fn said_day(&self, d: &str) -> String {
        if (FIRST..=LAST).contains(&d) { format!("toDate('{d}')") } else { self.day(d) }
    }

    fn moment(&self, t: &str, digits: usize) -> String {
        format!("toDateTime64('{t}', {}, 'UTC')", digits.min(9))
    }

    fn nothing(&self, ty: Ty) -> String {
        format!("CAST(NULL AS Nullable({}))", if ty == Ty::Time { "DateTime64(3)" } else { self.type_name(ty) })
    }

    fn constant(&self, v: &str, ty: &str) -> String {
        if ty == "decimal" && v != "NULL" {
            return format!("toDecimal128('{v}', 6)");
        }
        if let Some(x) = v.strip_prefix("DATE ") {
            return format!("toDate32({x})");
        }
        if let Some(x) = v.strip_prefix("TIMESTAMP ") {
            return format!("toDateTime64({x}, 3, 'UTC')");
        }
        if ty == "text" { v.replace('\\', "\\\\") } else { v.to_string() }
    }

    fn some_value(&self, ty: &str) -> String {
        format!("defaultValueOfTypeName('{}')", ty.replace('\'', "''"))
    }

    fn map(&self, pairs: &[(String, String)]) -> String {
        format!("map({})", pairs.iter().map(|(k, v)| format!("{k}, {v}")).collect::<Vec<_>>().join(", "))
    }

    fn record(&self, parts: &[(String, String)]) -> String {
        format!("tuple({})", parts.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(", "))
    }

    /// A list and a map hold values of one type. Several types make a tuple of it.
    fn own_value(&self, v: &Value) -> String {
        let one_type = |v: &[&Value]| v.windows(2).all(|w| std::mem::discriminant(w[0]) == std::mem::discriminant(w[1]));
        let all = |v: &[&Value]| v.iter().map(|v| self.own_value(v)).collect::<Vec<_>>().join(", ");
        match v {
            Value::Null => "NULL".into(),
            Value::String(s) => self.text(s),
            Value::Array(a) => {
                let a: Vec<&Value> = a.iter().collect();
                if one_type(&a) { format!("[{}]", all(&a)) } else { format!("({})", all(&a)) }
            }
            Value::Object(o) => {
                let (k, v): (Vec<&String>, Vec<&Value>) = o.iter().unzip();
                if one_type(&v) {
                    return self.map(&k.iter().zip(&v).map(|(k, v)| (self.text(k), self.own_value(v))).collect::<Vec<_>>());
                }
                let ty = |v: &Value| match v {
                    Value::Number(_) => "Float64",
                    Value::Bool(_) => "Bool",
                    _ => "String",
                };
                format!("CAST(tuple({}) AS Tuple({}))", all(&v), k.iter().zip(&v).map(|(k, v)| format!("{} {}", q(k), ty(v))).collect::<Vec<_>>().join(", "))
            }
            v => v.to_string(),
        }
    }

    fn real(&self, x: &str) -> String {
        format!("toFloat64({x})")
    }

    fn cast(&self, v: &str, ty: Ty) -> String {
        match ty {
            Ty::Int => format!("toInt64({v})"),
            // a decimal stays a decimal: cents must not become fractions of two
            Ty::Float => format!("CAST({v} AS Nullable(Float64))"),
            // what a function of the engine gives stays what it is: a list, a map, a state
            _ => v.to_string(),
        }
    }

    /// It keeps the 18 digits of the operands: money times a rate needs more.
    fn product(&self, a: &str, b: &str) -> String {
        format!("(toDecimal128(1, 0) * {a} * {b})")
    }

    /// It forgets how many digits each side has after the point.
    fn rest(&self, a: &str, b: &str, types: [Ty; 2]) -> String {
        let float = types.contains(&Ty::Float);
        let side = |x: &str| if float { self.real(x) } else if types.contains(&Ty::Dec) { format!("toDecimal128({x}, 18)") } else { x.to_string() };
        format!("({} % {})", side(a), side(&format!("nullif({b}, 0)")))
    }

    /// It wants the same number of digits after the point in all of them, and we do not know how many there are; and a float next to
    /// an exact number gives a column of two types.
    fn agree(&self, v: Vec<String>, bare: &[Option<String>], types: &[Ty]) -> Vec<String> {
        let whole = |n: &Option<String>| n.as_ref().is_some_and(|n| !n.contains('.'));
        let (float, unknown) = (types.contains(&Ty::Float), types.contains(&Ty::Unknown));
        let mixed = types.iter().filter(|t| **t == Ty::Dec).count() > 1;
        let one = |((v, t), n): ((String, &Ty), &Option<String>)| match t {
            Ty::Dec | Ty::Int if float && !whole(n) => self.real(&v),
            Ty::Dec if unknown => n.clone().unwrap_or(v),
            Ty::Dec | Ty::Int if mixed => format!("toDecimal128({v}, 18)"),
            _ => v,
        };
        v.into_iter().zip(types).zip(bare).map(one).collect()
    }

    fn whole_sum(&self, v: &str) -> String {
        v.to_string()
    }

    fn average(&self, v: &str) -> String {
        v.to_string()
    }

    fn wide(&self, v: &str) -> String {
        format!("toInt64({v})")
    }

    fn div(&self, a: &str, n: u64) -> String {
        format!("intDiv({a}, {n})")
    }

    fn no_number(&self, x: &str) -> String {
        format!("isNaN({x}) OR isInfinite({x})")
    }

    fn digits(&self, x: &str) -> String {
        format!("toFloat64OrNull(printf('%.10g', {x}))")
    }

    fn median(&self, x: &str) -> String {
        format!("quantileExact(0.5)({x})")
    }

    /// It calls different things by the same names: bytes instead of letters, half to even instead of half up.
    fn function(&self, f: Fun, a: &[String], ty: &dyn Fn(usize) -> Ty, zone: &str) -> String {
        let none = String::new();
        let x = a.first().unwrap_or(&none);
        let as_type = |t: Ty| format!("CAST({x} AS {})", self.type_name(t));
        match f {
            Fun::Hour => format!("toHour({x}, '{zone}')"),
            Fun::Weekday => format!("toDayOfWeek({x})"),
            Fun::Length | Fun::Lower | Fun::Upper => format!("{}UTF8({x})", f.name()),
            Fun::Substr => format!("substringUTF8({})", a.join(", ")),
            Fun::Round if !matches!(ty(0), Ty::Dec | Ty::Int) => round_half_up(x, a.get(1), "pow"),
            Fun::Int => as_type(Ty::Int),
            Fun::Float => as_type(Ty::Float),
            Fun::Text => as_type(Ty::Text),
            Fun::Date => as_type(Ty::Date),
            Fun::Abs | Fun::Ceil | Fun::Concat | Fun::Floor | Fun::Greatest | Fun::Least | Fun::Replace | Fun::Round | Fun::Trim => same_function(f, a),
        }
    }

    fn day_of(&self, x: &str, zone: Option<&str>) -> String {
        zone.map_or_else(|| format!("toDate32({x})"), |zone| format!("toDate32({x}, '{zone}')"))
    }

    /// Its functions for this end where `Date` ends.
    fn begin(&self, word: &str, d: &str) -> String {
        match word {
            "week" => format!("(toDate32({d}) - toIntervalDay(toDayOfWeek({d}) - 1))"),
            "month" => format!("makeDate32(toYear({d}), toMonth({d}), 1)"),
            "quarter" => format!("makeDate32(toYear({d}), toQuarter({d}) * 3 - 2, 1)"),
            _ => format!("makeDate32(toYear({d}), 1, 1)"),
        }
    }

    fn days(&self, op: &str, a: &str, b: &str, types: [Ty; 2]) -> Option<String> {
        Some(match (op, types) {
            ("-", [Ty::Date, Ty::Date]) => format!("dateDiff('day', {b}, {a})"),
            // the day after the last one of `Date` is the first one of 1970
            (_, [Ty::Date, Ty::Int]) => format!("(toDate32({a}) {op} {b})"),
            ("+", [Ty::Int, Ty::Date]) => format!("({a} + toDate32({b}))"),
            _ => return None,
        })
    }

    fn within(&self, from: &str, to: &str, days: u32, whole: bool) -> String {
        if whole { format!("{to} <= toDate32({from}) + {days}") } else { format!("{to} <= {from} + toIntervalSecond({})", u64::from(days) * 86400) }
    }

    fn seconds(&self, from: &str, to: &str) -> String {
        format!("dateDiff('second', {from}, {to})")
    }

    fn each_day(&self, lo: &str, hi: &str) -> String {
        format!("addDays(toDate32(assumeNotNull({lo})), arrayJoin(range(toUInt32(dateDiff('day', assumeNotNull({lo}), assumeNotNull({hi})) + 1))))")
    }

    fn earlier(&self, d: &str, word: &str, n: u32) -> String {
        let f = match word {
            "day" => "subtractDays",
            "week" => "subtractWeeks",
            "month" => "subtractMonths",
            "quarter" => "subtractQuarters",
            _ => "subtractYears",
        };
        format!("{f}({d}, {n})")
    }

    fn last_days(&self, n: u32) -> String {
        format!("RANGE BETWEEN {n} PRECEDING AND CURRENT ROW")
    }

    fn later(&self, x: &str, n: u32, unit: &str) -> String {
        plus_interval(x, n, unit)
    }

    fn sooner(&self, x: &str, n: u32, unit: &str) -> String {
        minus_interval(x, n, unit)
    }

    fn days_before(&self, t: &str, n: u32) -> String {
        format!("{t} - toIntervalDay({n})")
    }

    fn long_before(&self, t: &str, n: u32) -> String {
        minus_interval(&format!("toDateTime64('{t}', 6)"), n, "DAY")
    }

    fn minutes_after(&self, t: &str, n: &str) -> String {
        format!("{t} + toIntervalMinute({n})")
    }

    fn clock_text(&self, x: &str) -> String {
        format!("toString(toDateTime64({x}, 3, 'UTC'))")
    }

    fn arrival_text(&self, x: &str, time: bool) -> String {
        if time { format!("toString(toTimeZone({x}, 'UTC'))") } else { self.as_text(x) }
    }

    fn by_bytes(&self, x: &str) -> String {
        x.to_string()
    }

    fn as_text(&self, x: &str) -> String {
        format!("toString({x})")
    }

    fn maybe_text(&self, x: &str) -> String {
        format!("CAST({x} AS Nullable(String))")
    }

    fn there(&self, x: &str) -> String {
        format!("assumeNotNull({x})")
    }

    fn like(&self, x: &str, not: bool, pattern: &str) -> String {
        format!("({x}{} LIKE {pattern})", if not { " NOT" } else { "" })
    }

    fn matches(&self, x: &str, pattern: &str) -> String {
        format!("match({x}, {})", self.text(pattern))
    }

    fn replaced(&self, x: &str, pattern: &str, with: &str) -> String {
        format!("replaceRegexpAll({x}, {}, {})", self.text(pattern), self.text(with))
    }

    fn bare_key(&self, x: &str) -> String {
        format!("replaceRegexpOne({}, '^0+', '')", self.replaced(&format!("lowerUTF8({x})"), r"[^\p{L}\p{N}]", ""))
    }

    fn joined(&self, one: &str, by: &str) -> String {
        format!("arrayStringConcat(arrayMap(x -> x.2, arraySort(groupArray(({by}, {one})))), ', ')")
    }

    fn newest(&self, pack: &str, key: &str, cols: &[String], by: &str, from: &str, after: &str) -> String {
        let open: Vec<String> = cols.iter().enumerate().map(|(i, c)| format!("{pack}.{} AS {c}", i + 1)).collect();
        format!("(\n  SELECT {key}, {}\n  FROM (SELECT {key}, argMax(tuple({}), {by}) AS {pack} FROM {from} GROUP BY {key}){after}\n)", open.join(", "), cols.join(", "))
    }

    /// Without the tuple it would take the latest one that is there.
    fn latest(&self, v: &str, by: &str) -> String {
        format!("argMax(tuple({v}), {by}).1")
    }

    fn cheapest(&self, v: &str, by: &str) -> String {
        format!("argMin({v}, {by})")
    }

    fn as_of(&self, rows: &str, alias: &str, on: &[String], time: &str, at: &str) -> String {
        asof_join(rows, alias, on, time, at)
    }

    fn as_of_needs_column(&self) -> bool {
        true
    }

    /// The hash of a small number is not the hash of the same number in more bytes, but both read the same.
    fn among(&self, cols: &[String], keys: &str, nulls: bool) -> String {
        if !nulls {
            return among_present(cols, keys);
        }
        format!("sipHash64(tuple({})) IN (SELECT sipHash64(tuple(* APPLY(toString) APPLY(toNullable))) FROM {keys})", cols.iter().map(|c| format!("toNullable(toString({c}))")).collect::<Vec<_>>().join(", "))
    }

    fn hash(&self, cols: &[String]) -> String {
        format!("sipHash64(tuple({}))", cols.join(", "))
    }

    fn other(&self, a: &[String], b: &[String]) -> String {
        format!("{} <> {}", self.hash(a), self.hash(b))
    }

    fn alike(&self, a: &str, b: &str) -> String {
        format!("{a} <=> {b}")
    }

    fn neighbour(&self, next: bool, x: &str, over: &str) -> String {
        format!("{}(toNullable({x})) OVER ({over} ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)", if next { "leadInFrame" } else { "lagInFrame" })
    }

    fn different(&self, x: &str, over: &str) -> String {
        count_distinct(x, over)
    }

    fn sorted(&self, x: &str, down: bool) -> String {
        missing_last(x, down)
    }

    fn all_but(&self, cols: &str, _: &[String]) -> String {
        format!("* EXCEPT ({cols})")
    }

    fn row(&self, parts: &str) -> String {
        format!("tuple({parts})")
    }

    fn count_if(&self, cond: &str) -> String {
        format!("countIf({cond})")
    }

    fn count_keys(&self, key: &str) -> String {
        format!("uniqExact({})", self.row(key))
    }

    /// The arms of a union need one type, and `NULL` has another one than a list: lists are all lists.
    fn carried(&self, v: Option<&str>) -> String {
        format!("[{}]", v.unwrap_or_default())
    }

    fn taken(&self, column: &str) -> String {
        format!("arrayElementOrNull(groupArrayArray({column}), 1)")
    }

    fn nth(&self, values: &[String], n: &str) -> String {
        in_a_list(values, n)
    }

    fn by_value(&self, c: &str) -> String {
        format!("if(toTypeName({c}) LIKE '%String%', CAST({c} AS Nullable(String)), coalesce(printf('%.12g', toFloat64OrNull(CAST({c} AS Nullable(String))) + 0), CAST({c} AS Nullable(String))))")
    }

    fn columns_of(&self, names: &str) -> String {
        format!("SELECT concat(database, '.', table) AS source, name AS col, type AS is_type FROM system.columns WHERE concat(database, '.', table) IN ({names})")
    }

    fn columns_besides(&self, table: &str, named: &str) -> String {
        format!("SELECT name AS col, type AS ty FROM system.columns WHERE concat(database, '.', table) = {table} AND name NOT IN ({named})")
    }

    fn values_of_columns(&self, rows: &str) -> String {
        format!(
            "SELECT col, count() AS vals__, sum(n__) AS rows__, arrayStringConcat(arrayMap(x -> concat(left(x.2, 40), ' (', toString(-x.1), ')'), arraySlice(arraySort(groupArray((-toInt64(n__), v__))), 1, 5)), ', ') AS top__ FROM (SELECT kv.1 AS col, trim(BOTH '\"' FROM kv.2) AS v__, count() AS n__ \
             FROM (SELECT arrayJoin(JSONExtractKeysAndValuesRaw(formatRowNoNewline('JSONEachRow', *))) AS kv FROM {rows}) WHERE kv.2 != 'null' GROUP BY col, v__) GROUP BY col"
        )
    }

    fn plain_type(&self, ty: &str) -> String {
        format!("NOT {}", self.matches(ty, "^((Nullable|LowCardinality)[(])*(Array|Tuple|Map|Nested|JSON|AggregateFunction|Date|Time|Float|Decimal)"))
    }

    fn flag_type(&self, ty: &str) -> String {
        bool_or_enum(ty)
    }

    fn snake_case(&self, x: &str) -> String {
        format!("lower({})", self.replaced(x, "([a-z0-9])([A-Z])", r"\1_\2"))
    }

    fn describe(&self, rows: &str) -> String {
        format!("DESCRIBE TABLE {rows}")
    }

    fn stop_if_there(&self, name: &str, words: &str) -> String {
        format!("SELECT {} AS stop FROM system.tables WHERE concat(database, '.', name) = {};\n", self.stop(words), self.text(name))
    }

    fn merging(&self, names: &str) -> Option<String> {
        Some(format!("SELECT concat(database, '.', name) AS source FROM system.tables WHERE engine LIKE '%ReplacingMergeTree' AND concat(database, '.', name) IN ({names});\n"))
    }

    fn too_far(&self, day: &str, table: &str, column: &str) -> Option<(&'static str, String)> {
        let sql = || format!("SELECT type FROM system.columns WHERE concat(database, '.', table) = {} AND name = {} AND type IN ('Date', 'Nullable(Date)', 'LowCardinality(Date)', 'LowCardinality(Nullable(Date))')", self.text(table), self.text(column));
        // the last one is also what every later day would become
        (!(FIRST..LAST).contains(&day)).then(|| ("a Date, which lasts from 1970-01-01 to 2149-06-06", sql()))
    }

    fn stored(&self, table: &str) -> String {
        format!("{table} FINAL")
    }

    /// It wants the alias before FINAL.
    fn aliased(&self, from: &str) -> String {
        from.strip_suffix(" FINAL").map_or(format!("{from} AS t"), |b| format!("{b} AS t FINAL"))
    }

    fn some_rows(&self, table: &str, last: bool, merges: bool, cond: &str) -> String {
        rows_with(table, last, merges, cond)
    }

    fn one_of_each(&self, select: &str, key: &str, by: &str, last: bool) -> String {
        qualified(select, key, &self.sorted(by, last))
    }

    /// A missing partner of a join gives 0 and '' here, not nothing, unless somebody asks for it.
    fn own_table(&self, text: &str, mine: bool, session: &str) -> String {
        if mine && text.to_uppercase().contains("JOIN") && !session.contains("join_use_nulls") {
            return format!("(SELECT * FROM (\n{text}\n) SETTINGS join_use_nulls = 0)");
        }
        format!("(\n{text}\n)")
    }

    fn temp(&self, name: &str) -> String {
        format!("CREATE TEMPORARY TABLE {name} AS")
    }

    fn schema(&self, name: &str) -> String {
        make_schema("DATABASE", name)
    }

    fn stop(&self, words: &str) -> String {
        format!("throwIf(count() > 0, {})", self.text(words))
    }

    fn house(&self, name: &str) -> Option<String> {
        Some(format!("{HOUSE}.out_{}", flat_name(name)))
    }

    fn storage(&self, own: &Own, key: &[String], thing: Option<&str>) -> Checked<()> {
        merge_tree::read(own, key, thing).map(|_| ())
    }

    fn storage_columns(&self, own: &Own, has: &dyn Fn(&str) -> bool) -> Vec<String> {
        merge_tree::columns(own, has)
    }

    fn kept(&self, own: &Own, key: &[String], name: &dyn Fn(&str) -> Option<String>) -> Option<Kept> {
        Some(merge_tree::kept(own, key, name))
    }

    fn gone(&self, own: &Own) -> Option<String> {
        merge_tree::gone(own)
    }

    fn try_kept(&self, k: &Kept, sql: &str) -> String {
        let tried = format!("{HOUSE}.tried");
        format!("DROP TABLE IF EXISTS {tried};\n{}DROP TABLE {tried};\n", merge_tree::table(k, &tried, &format!("SELECT *, toUInt64(1) AS _v, toUInt8(0) AS _gone FROM (\n{sql}\n) AS r")))
    }

    fn make_memory(&self) -> String {
        format!(
            "CREATE DATABASE IF NOT EXISTS {HOUSE};\nCREATE TABLE IF NOT EXISTS {HOUSE}.seen(source String, arrives String, upto String, row_count UInt64, last_count UInt64, since String, print String, v UInt64) ENGINE = ReplacingMergeTree(v) ORDER BY source;\n\
             CREATE TABLE IF NOT EXISTS {HOUSE}.made(name String, cols String, version UInt64) ENGINE = ReplacingMergeTree(version) ORDER BY name;\n"
        )
    }

    fn note(&self, name: &str, text: &str, version: u64) -> String {
        insert_note(name, &self.text(text), version)
    }

    /// There is no transaction. So every question comes first, and what is written stands between two marks: if the second one is missing,
    /// nobody trusts what is stored.
    fn refresh(&self, acts: &[Act], v: u64) -> String {
        let one = |a: &Act| match a {
            Act::Ask(s) => s.clone(),
            Act::Reshape { table, drop, rename } => new_columns(table, drop, rename),
            // people read a view, which comes behind its table
            Act::Place { .. } => String::new(),
            Act::Write(w) => self.write(w, v),
            Act::View { name, sql, was_table } => view(self.schema(name), name, sql, *was_table),
            Act::Note { name, text, version } => self.note(name, text, *version),
            Act::Forget { name, ours } => (if *ours { format!("DROP TABLE IF EXISTS {name};\n") } else { String::new() }) + &self.note(name, "", v),
            Act::Seen(ends) => insert_seen(ends, &format!(", {v}")),
        };
        let (asked, written): (Vec<&Act>, Vec<&Act>) = acts.iter().partition(|a| matches!(a, Act::Ask(_)));
        let all = |acts: Vec<&Act>| acts.into_iter().map(one).collect::<String>();
        format!("{}{}{}{}", all(asked), self.note("(run)", "started", 2 * v), all(written), self.note("(run)", "done", 2 * v + 1))
    }

    /// It is not written yet: the rows from before without those that changed, and the new ones.
    fn touched(&self, _: &str, was: &str, w: Option<&Write>) -> String {
        let Some(w) = w else { return was.to_string() };
        let (all, t) = (w.cols.join(", "), &w.temp);
        if w.same { format!("(SELECT {all} FROM {was} WHERE NOT ({0}) UNION ALL SELECT {all} FROM {t}_new WHERE {0})", w.changed) } else { format!("{t}_new") }
    }

    fn deploy(&self, steps: &[Step]) -> String {
        let mut swap = String::new();
        let mut one = |s: &Step| match s {
            Step::Ask(s) => s.clone(),
            Step::Beside(b) => {
                let (name, new, sql) = (&b.name, &b.new, &b.sql);
                let (make, after) = b.stored.as_ref().map_or((format!("ENGINE = MergeTree ORDER BY {} SETTINGS allow_nullable_key = 1", sorting(&b.key)), &[][..]), |k| (k.whole.clone(), &k.after));
                let after: String = after.iter().map(|a| format!("ALTER TABLE {new} {a};\n")).collect();
                swap += &exchange(name, new);
                self.schema(name) + &format!("DROP TABLE IF EXISTS {new};\nCREATE TABLE {new} {make} EMPTY AS\n{sql};\n{after}INSERT INTO {new} ({})\n{sql};\n", b.cols.join(", "))
            }
            Step::Swap => std::mem::take(&mut swap),
        };
        steps.iter().map(&mut one).collect()
    }

    /// A table over all tables of this name: over none the first time.
    fn before(&self, name: &str, new: &str, temp: &str, cols: &[(String, String)]) -> (String, String) {
        let mut parts = name_parts(name);
        let named: String = parts.pop().unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || c == '_' { c.to_string() } else { format!("\\{c}") }).collect();
        let of = parts.last().map_or("currentDatabase()".to_string(), |s| self.text(s));
        let (t, alias) = if crate::sql::hides(cols) { ("t.", " AS t") } else { ("", "") };
        let columns: Vec<String> = cols.iter().map(|(now, then)| if now == then { format!("{t}{}", q(now)) } else { format!("{t}{} AS {}", q(now), q(then)) }).collect();
        (format!("CREATE TEMPORARY TABLE {temp} ENGINE = Merge({of}, {}) EMPTY AS SELECT {} FROM {new}{alias};\n", self.text(&format!("^{named}$")), columns.join(", ")), temp.to_string())
    }

    fn dice(&self, of: &str, salt: &str, n: usize) -> String {
        format!("cityHash64({of}, '{salt}') % {n}")
    }

    fn numbers(&self, name: &str, n: usize) -> String {
        format!("(SELECT number AS {name} FROM numbers({n}))")
    }

    fn given(&self, name: &str, cells: &[Cell], rows: &[(usize, Vec<String>)], _: &str) -> String {
        let types = cells.iter().enumerate().map(|(i, c)| {
            let ty = crate::world::type_name(&c.ty, self);
            let null = c.values.iter().any(|v| v == "NULL") || rows.iter().any(|r| r.1[i] == "NULL");
            format!("{} {}", q(&c.name), if null && !ty.starts_with("Nullable(") { format!("Nullable({ty})") } else { ty })
        });
        let table = format!("CREATE TEMPORARY TABLE {name} (w__ UInt64, {});\n", types.collect::<Vec<_>>().join(", "));
        if rows.is_empty() {
            return table;
        }
        // the column has the type already
        let value = |(v, c): (&String, &Cell)| if crate::world::own_type(&c.ty) { v.clone() } else { self.constant(v, "text") };
        let lines: Vec<String> = rows.iter().map(|(w, row)| format!("({w}, {})", row.iter().zip(cells).map(value).collect::<Vec<_>>().join(", "))).collect();
        format!("{table}INSERT INTO {name} VALUES\n{};\n", lines.join(",\n"))
    }
}

impl Click {
    /// What a row was goes before what it is, and both are newer than what is there.
    fn write(&self, w: &Write, v: u64) -> String {
        let (table, t, all) = (&w.table, &w.temp, w.cols.join(", "));
        let (gone, new) = (2 * v, 2 * v + 1);
        if !w.same {
            let rows = format!("SELECT {all}, toUInt64({new}) AS _v, toUInt8(0) AS _gone FROM {t}_new");
            // people read the old table until the new one is full
            return match &w.stored {
                Some(k) => {
                    let new = format!("{table}__new");
                    format!("DROP TABLE IF EXISTS {new};\n{}INSERT INTO {new} {rows};\n{}", merge_tree::table(k, &new, &rows), exchange(table, &new))
                }
                None => format!("CREATE OR REPLACE TABLE {table} ENGINE = ReplacingMergeTree(_v, _gone) ORDER BY {} SETTINGS allow_nullable_key = 1 AS {rows};\n", sorting(&w.key)),
            };
        }
        let mut s = format!("INSERT INTO {table} ({all}, _v, _gone) SELECT {all}, {new} AS _v, 0 AS _gone FROM {t}_new WHERE {}", w.changed);
        if !w.key.is_empty() {
            s += &format!(" UNION ALL SELECT {all}, {gone} AS _v, 1 AS _gone FROM {t}_old WHERE {}", w.changed);
            // sorted, parted or thrown away by more than its key: the old version lies elsewhere and must be covered there
            if w.stored.is_none() {
                s += &format!(" AND NOT ({})", self.among(&w.key, &format!("(SELECT {} FROM {t}_new)", w.key.join(", ")), w.nulls));
            }
        }
        s + ";\n"
    }
}

/// The table `new` takes the place of the one that people read, if there is one.
fn exchange(name: &str, new: &str) -> String {
    format!("CREATE TABLE IF NOT EXISTS {name} AS {new};\nEXCHANGE TABLES {new} AND {name};\nDROP TABLE {new};\n")
}

fn sorting(key: &[String]) -> String {
    if key.is_empty() { "tuple()".to_string() } else { format!("({})", key.join(", ")) }
}
