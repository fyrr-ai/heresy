//! DuckDB: one file, one process that writes, and a transaction around the whole run.

use super::*;
use crate::sql::q;

pub struct Duck;

static ABOUT: About = About {
    word: "duck",
    title: "DuckDB",
    program: "duckdb",
    variable: "DUCKDB",
    memory: ":memory:",
    readers: 4,
    backslash: false,
    exact_names: false,
    tables_are_copies: true,
    renames_keys: true,
    endings: &[],
    functions: include_str!("duck.txt"),
    settings: "",
    reserved: "
    all analyse analyze and anti any array as asc asof asymmetric at authorization binary both by case cast check collate collation column concurrently constraint create cross default deferrable desc describe distinct do else end
    except false fetch for foreign freeze from full glob group having ilike in initially inner intersect into is isnull join lambda lateral leading left like limit natural not notnull null offset on only or order outer overlaps pivot
    pivot_longer pivot_wider placing positional primary qualify references returning right select semi show similar some summarize symmetric table tablesample then to trailing true union unique unpack unpivot using variadic verbose
    when where window with
",
    beside: &[],
    raised: "Error: ",
    query_end: "",
};

impl Database for Duck {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn run(&self, db: &str, read: bool, script: &str) -> Result<Vec<Value>, String> {
        let mut args = vec!["-no-agent", "-bail", "-jsonlines"];
        args.extend(read.then_some("-readonly"));
        args.push(db);
        let threads = std::env::var("THREADS").map(|n| format!("SET threads = {n};\n")).unwrap_or_default();
        crate::engine::answers(&ABOUT, &args, threads + script)
    }

    fn type_name(&self, ty: Ty) -> &'static str {
        match ty {
            Ty::Int => "BIGINT",
            Ty::Dec => "DECIMAL(38, 6)",
            Ty::Bool => "BOOLEAN",
            Ty::Date => "DATE",
            Ty::Time => "TIMESTAMP",
            Ty::Text => "VARCHAR",
            Ty::Float | Ty::Null | Ty::Unknown => "DOUBLE",
        }
    }

    fn list_of(&self, one: &str) -> String {
        format!("{one}[]")
    }

    fn bare_type(&self, ty: &str) -> String {
        ty.trim().to_string()
    }

    fn family(&self, ty: &str) -> Option<&'static str> {
        family(&self.bare_type(ty))
    }

    fn text(&self, t: &str) -> String {
        format!("'{}'", t.replace('\'', "''"))
    }

    fn number(&self, n: &str) -> String {
        n.to_string()
    }

    fn day(&self, d: &str) -> String {
        format!("DATE '{d}'")
    }

    fn said_day(&self, d: &str) -> String {
        self.day(d)
    }

    fn moment(&self, t: &str, digits: usize) -> String {
        format!("TIMESTAMP{} '{t}'", if digits > 6 { "_NS" } else { "" })
    }

    fn nothing(&self, ty: Ty) -> String {
        format!("CAST(NULL AS {})", self.type_name(ty))
    }

    fn constant(&self, v: &str, _: &str) -> String {
        v.to_string()
    }

    fn some_value(&self, ty: &str) -> String {
        format!("CAST(NULL AS {ty})")
    }

    fn map(&self, pairs: &[(String, String)]) -> String {
        format!("MAP {{{}}}", pairs.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", "))
    }

    fn record(&self, parts: &[(String, String)]) -> String {
        format!("{{{}}}", parts.iter().map(|(n, v)| format!("'{n}': {v}")).collect::<Vec<_>>().join(", "))
    }

    fn own_value(&self, v: &Value) -> String {
        match v {
            Value::Null => "NULL".into(),
            Value::String(s) => self.text(s),
            Value::Array(a) => format!("[{}]", a.iter().map(|v| self.own_value(v)).collect::<Vec<_>>().join(", ")),
            Value::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", self.text(k), self.own_value(v))).collect::<Vec<_>>().join(", ")),
            v => v.to_string(),
        }
    }

    fn real(&self, x: &str) -> String {
        format!("CAST({x} AS DOUBLE)")
    }

    fn cast(&self, v: &str, ty: Ty) -> String {
        match ty {
            Ty::Int => format!("CAST({v} AS BIGINT)"),
            // a decimal stays a decimal: cents must not become fractions of two
            Ty::Float => format!("CAST({v} AS DOUBLE)"),
            // what a function of the engine gives stays what it is: a list, a map, a state
            _ => v.to_string(),
        }
    }

    fn product(&self, a: &str, b: &str) -> String {
        format!("({a} * {b})")
    }

    /// It would make a float of a large whole number.
    fn rest(&self, a: &str, b: &str, types: [Ty; 2]) -> String {
        let exact = types.contains(&Ty::Dec) && !types.contains(&Ty::Float);
        let side = |x: &str, t: Ty| if exact && t == Ty::Int { format!("CAST({x} AS DECIMAL(18, 0))") } else { x.to_string() };
        format!("({} % {})", side(a, types[0]), side(&format!("nullif({b}, 0)"), types[1]))
    }

    fn agree(&self, v: Vec<String>, _: &[Option<String>], _: &[Ty]) -> Vec<String> {
        v
    }

    /// It adds them up in a wider type, which leaves it as text.
    fn whole_sum(&self, v: &str) -> String {
        format!("CAST({v} AS BIGINT)")
    }

    fn average(&self, v: &str) -> String {
        v.to_string()
    }

    fn wide(&self, v: &str) -> String {
        v.to_string()
    }

    fn div(&self, a: &str, n: u64) -> String {
        format!("(({a}) // {n})")
    }

    fn no_number(&self, x: &str) -> String {
        format!("isnan({x}) OR isinf({x})")
    }

    fn digits(&self, x: &str) -> String {
        format!("CAST(printf('%.10g', {x}) AS DOUBLE)")
    }

    fn median(&self, x: &str) -> String {
        format!("median({x})")
    }

    fn function(&self, f: Fun, a: &[String], ty: &dyn Fn(usize) -> Ty, zone: &str) -> String {
        let none = String::new();
        let x = a.first().unwrap_or(&none);
        let as_type = |t: Ty| format!("CAST({x} AS {})", self.type_name(t));
        match f {
            Fun::Hour => format!("hour(timezone('{zone}', timezone('UTC', {x})))"),
            Fun::Weekday => format!("isodow({x})"),
            // `concat` would leave a part out that is missing
            Fun::Concat => format!("({})", a.iter().enumerate().map(|(i, x)| if ty(i) == Ty::Text { x.clone() } else { self.as_text(x) }).collect::<Vec<_>>().join(" || ")),
            Fun::Round if !matches!(ty(0), Ty::Dec | Ty::Int) => round_half_up(x, a.get(1), "power"),
            // it would round
            Fun::Int if ty(0) != Ty::Text => format!("CAST(trunc({x}) AS BIGINT)"),
            Fun::Int => as_type(Ty::Int),
            Fun::Float => as_type(Ty::Float),
            Fun::Text => as_type(Ty::Text),
            Fun::Date => as_type(Ty::Date),
            Fun::Abs | Fun::Ceil | Fun::Floor | Fun::Greatest | Fun::Least | Fun::Length | Fun::Lower | Fun::Replace | Fun::Round | Fun::Substr | Fun::Trim | Fun::Upper => same_function(f, a),
        }
    }

    fn day_of(&self, x: &str, zone: Option<&str>) -> String {
        match zone {
            None | Some("UTC") => format!("CAST({x} AS DATE)"),
            Some(zone) => format!("CAST(timezone('{zone}', timezone('UTC', {x})) AS DATE)"),
        }
    }

    fn begin(&self, word: &str, d: &str) -> String {
        format!("CAST(date_trunc('{word}', {d}) AS DATE)")
    }

    fn days(&self, _: &str, _: &str, _: &str, _: [Ty; 2]) -> Option<String> {
        None
    }

    fn within(&self, from: &str, to: &str, days: u32, whole: bool) -> String {
        if whole { format!("{to} <= {from} + {days}") } else { format!("{to} <= {from} + INTERVAL {} SECOND", u64::from(days) * 86400) }
    }

    fn seconds(&self, from: &str, to: &str) -> String {
        format!("date_diff('second', {from}, {to})")
    }

    fn each_day(&self, lo: &str, hi: &str) -> String {
        format!("CAST(unnest(generate_series({lo}, {hi}, INTERVAL 1 DAY)) AS DATE)")
    }

    fn earlier(&self, d: &str, word: &str, n: u32) -> String {
        let (n, unit) = if word == "quarter" { (n * 3, "MONTH".to_string()) } else { (n, word.to_uppercase()) };
        format!("CAST({d} - INTERVAL {n} {unit} AS DATE)")
    }

    fn last_days(&self, n: u32) -> String {
        format!("RANGE BETWEEN INTERVAL {n} DAY PRECEDING AND CURRENT ROW")
    }

    fn later(&self, x: &str, n: u32, unit: &str) -> String {
        plus_interval(x, n, unit)
    }

    fn sooner(&self, x: &str, n: u32, unit: &str) -> String {
        minus_interval(x, n, unit)
    }

    fn days_before(&self, t: &str, n: u32) -> String {
        minus_interval(t, n, "DAY")
    }

    fn long_before(&self, t: &str, n: u32) -> String {
        minus_interval(&format!("TIMESTAMP '{t}'"), n, "DAY")
    }

    fn minutes_after(&self, t: &str, n: &str) -> String {
        format!("{t} + {n} * INTERVAL 1 MINUTE")
    }

    fn clock_text(&self, x: &str) -> String {
        self.as_text(x)
    }

    fn arrival_text(&self, x: &str, _: bool) -> String {
        self.as_text(x)
    }

    fn by_bytes(&self, x: &str) -> String {
        x.to_string()
    }

    fn as_text(&self, x: &str) -> String {
        format!("CAST({x} AS VARCHAR)")
    }

    fn maybe_text(&self, x: &str) -> String {
        self.as_text(x)
    }

    fn there(&self, x: &str) -> String {
        x.to_string()
    }

    fn like(&self, x: &str, not: bool, pattern: &str) -> String {
        // it has no such sign before somebody names one
        let sign = if pattern.starts_with('\'') && !pattern.contains('\\') { "" } else { " ESCAPE '\\'" };
        format!("({x}{} LIKE {pattern}{sign})", if not { " NOT" } else { "" })
    }

    fn matches(&self, x: &str, pattern: &str) -> String {
        format!("regexp_matches({x}, {})", self.text(pattern))
    }

    fn replaced(&self, x: &str, pattern: &str, with: &str) -> String {
        format!("regexp_replace({x}, {}, {}, 'g')", self.text(pattern), self.text(with))
    }

    fn bare_key(&self, x: &str) -> String {
        format!("ltrim({}, '0')", self.replaced(&format!("lower({x})"), r"[^\p{L}\p{N}]", ""))
    }

    fn joined(&self, one: &str, by: &str) -> String {
        format!("string_agg({one}, ', ' ORDER BY {by})")
    }

    fn newest(&self, pack: &str, key: &str, cols: &[String], by: &str, from: &str, after: &str) -> String {
        let all: Vec<String> = cols.iter().map(|c| format!("{c} := {c}")).collect();
        let open: Vec<String> = cols.iter().map(|c| format!("{pack}.{c} AS {c}")).collect();
        format!("(\n  SELECT {key}, {}\n  FROM (SELECT {key}, arg_max(struct_pack({}), {by}) AS {pack} FROM {from} GROUP BY {key}){after}\n)", open.join(", "), all.join(", "))
    }

    /// Without the pack it would take the latest one that is there.
    fn latest(&self, v: &str, by: &str) -> String {
        format!("arg_max(struct_pack(v := {v}), {by}).v")
    }

    fn cheapest(&self, v: &str, by: &str) -> String {
        format!("arg_min({v}, {by})")
    }

    fn as_of(&self, rows: &str, alias: &str, on: &[String], time: &str, at: &str) -> String {
        asof_join(rows, alias, on, time, at)
    }

    fn as_of_needs_column(&self) -> bool {
        false
    }

    /// `IN` would never find a missing value.
    fn among(&self, cols: &[String], keys: &str, nulls: bool) -> String {
        if !nulls {
            return among_present(cols, keys);
        }
        let (names, on): (Vec<String>, Vec<String>) = cols.iter().enumerate().map(|(i, c)| (format!("c{i}__"), self.alike(&format!("k__.c{i}__"), c))).unzip();
        format!("EXISTS (SELECT 1 FROM (SELECT * FROM {keys}) AS k__({}) WHERE {})", names.join(", "), on.join(" AND "))
    }

    fn hash(&self, cols: &[String]) -> String {
        format!("hash({})", cols.join(", "))
    }

    fn other(&self, a: &[String], b: &[String]) -> String {
        format!("({}) IS DISTINCT FROM ({})", a.join(", "), b.join(", "))
    }

    fn alike(&self, a: &str, b: &str) -> String {
        format!("{a} IS NOT DISTINCT FROM {b}")
    }

    fn neighbour(&self, next: bool, x: &str, over: &str) -> String {
        format!("{}({x}) OVER ({over})", if next { "lead" } else { "lag" })
    }

    fn different(&self, x: &str, over: &str) -> String {
        count_distinct(x, over)
    }

    fn sorted(&self, x: &str, down: bool) -> String {
        missing_last(x, down)
    }

    fn all_but(&self, cols: &str, _: &[String]) -> String {
        format!("* EXCLUDE ({cols})")
    }

    fn row(&self, parts: &str) -> String {
        format!("row({parts})")
    }

    fn count_if(&self, cond: &str) -> String {
        format!("count(*) FILTER (WHERE {cond})")
    }

    fn count_keys(&self, key: &str) -> String {
        format!("count(DISTINCT {})", self.row(key))
    }

    fn carried(&self, v: Option<&str>) -> String {
        v.unwrap_or("NULL").to_string()
    }

    fn taken(&self, column: &str) -> String {
        format!("any_value({column})")
    }

    fn nth(&self, values: &[String], n: &str) -> String {
        in_a_list(values, n)
    }

    fn by_value(&self, c: &str) -> String {
        format!("CASE WHEN typeof({c}) = 'VARCHAR' THEN CAST({c} AS VARCHAR) ELSE coalesce(printf('%.12g', TRY_CAST(CAST({c} AS VARCHAR) AS DOUBLE) + 0), CAST({c} AS VARCHAR)) END")
    }

    fn columns_of(&self, names: &str) -> String {
        format!("SELECT table_schema || '.' || table_name AS source, column_name AS col, data_type AS is_type FROM information_schema.columns WHERE table_schema || '.' || table_name IN ({names})")
    }

    fn columns_besides(&self, table: &str, named: &str) -> String {
        format!("SELECT column_name AS col, data_type AS ty FROM information_schema.columns WHERE table_schema || '.' || table_name = {table} AND column_name NOT IN ({named})")
    }

    fn values_of_columns(&self, rows: &str) -> String {
        format!(
            "SELECT col, count(*) AS vals__, sum(n__) AS rows__, string_agg(CASE WHEN r__ <= 5 THEN concat(left(v__, 40), ' (', n__, ')') END, ', ' ORDER BY r__) AS top__ FROM (SELECT col, value AS v__, count(*) AS n__, row_number() OVER (PARTITION BY col ORDER BY count(*) DESC, value) AS r__ \
             FROM (UNPIVOT (SELECT CAST(COLUMNS(*) AS VARCHAR) FROM {rows}) ON COLUMNS(*) INTO NAME col VALUE value) GROUP BY col, value) GROUP BY col"
        )
    }

    fn plain_type(&self, ty: &str) -> String {
        format!("NOT {}", self.matches(ty, r"\[\]$|^(STRUCT|MAP|JSON|TIME|DATE|DOUBLE|FLOAT|DECIMAL)"))
    }

    fn flag_type(&self, ty: &str) -> String {
        bool_or_enum(ty)
    }

    fn snake_case(&self, x: &str) -> String {
        format!("lower({})", self.replaced(x, "([a-z0-9])([A-Z])", r"\1_\2"))
    }

    fn describe(&self, rows: &str) -> String {
        format!("SELECT column_name AS name, column_type AS type FROM (DESCRIBE SELECT * FROM {rows} AS t)")
    }

    fn stop_if_there(&self, name: &str, words: &str) -> String {
        format!("SELECT {} AS stop FROM information_schema.tables WHERE table_schema || '.' || table_name = {};\n", self.stop(words), self.text(name))
    }

    fn merging(&self, _: &str) -> Option<String> {
        None
    }

    fn too_far(&self, _: &str, _: &str, _: &str) -> Option<(&'static str, String)> {
        None
    }

    fn stored(&self, table: &str) -> String {
        table.to_string()
    }

    fn aliased(&self, from: &str) -> String {
        format!("{from} AS t")
    }

    fn some_rows(&self, table: &str, last: bool, merges: bool, cond: &str) -> String {
        rows_with(table, last, merges, cond)
    }

    fn one_of_each(&self, select: &str, key: &str, by: &str, last: bool) -> String {
        qualified(select, key, &self.sorted(by, last))
    }

    fn own_table(&self, text: &str, _: bool, _: &str) -> String {
        format!("(\n{text}\n)")
    }

    fn temp(&self, name: &str) -> String {
        format!("CREATE TEMP TABLE {name} AS")
    }

    fn schema(&self, name: &str) -> String {
        make_schema("SCHEMA", name)
    }

    fn stop(&self, words: &str) -> String {
        format!("CASE WHEN count(*) > 0 THEN error({}) END", self.text(words))
    }

    fn house(&self, _: &str) -> Option<String> {
        None
    }

    fn storage(&self, own: &Own, _: &[String], _: Option<&str>) -> Checked<()> {
        Err(merge_tree::nothing_to_choose(own))
    }

    fn storage_columns(&self, _: &Own, _: &dyn Fn(&str) -> bool) -> Vec<String> {
        vec![]
    }

    fn kept(&self, _: &Own, _: &[String], _: &dyn Fn(&str) -> Option<String>) -> Option<Kept> {
        None
    }

    fn gone(&self, _: &Own) -> Option<String> {
        None
    }

    fn try_kept(&self, _: &Kept, _: &str) -> String {
        String::new()
    }

    fn make_memory(&self) -> String {
        format!(
            "CREATE SCHEMA IF NOT EXISTS {HOUSE};\nCREATE TABLE IF NOT EXISTS {HOUSE}.seen(source VARCHAR, arrives VARCHAR, upto VARCHAR, row_count BIGINT, last_count BIGINT, since VARCHAR, print VARCHAR);\nCREATE TABLE IF NOT EXISTS {HOUSE}.made(name VARCHAR, cols VARCHAR, version BIGINT);\n"
        )
    }

    fn note(&self, name: &str, text: &str, version: u64) -> String {
        forget(name) + &insert_note(name, &self.text(text), version)
    }

    /// One transaction: whoever reads sees all of the run or nothing of it.
    fn refresh(&self, acts: &[Act], _: u64) -> String {
        let one = |a: &Act| match a {
            Act::Ask(s) => s.clone(),
            Act::Reshape { table, drop, rename } => new_columns(table, drop, rename),
            Act::Place { name, was_view } => self.schema(name) + &if *was_view { format!("DROP VIEW IF EXISTS {name};\n") } else { String::new() },
            Act::Write(w) => {
                let (table, t, all, changed) = (&w.table, &w.temp, w.cols.join(", "), &w.changed);
                if w.same {
                    format!("DELETE FROM {table} WHERE {changed};\nINSERT INTO {table} ({all}) SELECT {all} FROM {t}_new WHERE {changed};\n")
                } else {
                    format!("CREATE OR REPLACE TABLE {table} AS SELECT {all} FROM {t}_new;\n")
                }
            }
            Act::View { name, sql, was_table } => view(self.schema(name), name, sql, *was_table),
            Act::Note { name, text, version } => self.note(name, text, *version),
            Act::Forget { name, ours } => (if *ours { format!("DROP TABLE IF EXISTS {name};\n") } else { String::new() }) + &forget(name),
            Act::Seen(ends) => format!("DELETE FROM {HOUSE}.seen;\n") + &insert_seen(ends, ""),
        };
        format!("BEGIN;\n{}COMMIT;\n", acts.iter().map(one).collect::<String>())
    }

    fn touched(&self, table: &str, _: &str, _: Option<&Write>) -> String {
        table.to_string()
    }

    fn deploy(&self, steps: &[Step]) -> String {
        let mut swap = String::new();
        let mut one = |s: &Step| match s {
            Step::Ask(s) => s.clone(),
            Step::Beside(b) => {
                let (name, new) = (&b.name, &b.new);
                swap += &format!("DROP TABLE {name};\nALTER TABLE {new} RENAME TO {};\n", q(&crate::native::name_parts(name).pop().unwrap_or_default()));
                self.schema(name) + &format!("CREATE OR REPLACE TABLE {new} AS\n{};\nCREATE TABLE IF NOT EXISTS {name} AS SELECT * FROM {new} LIMIT 0;\n", b.sql)
            }
            Step::Swap => std::mem::take(&mut swap),
        };
        format!("BEGIN;\n{}COMMIT;\n", steps.iter().map(&mut one).collect::<String>())
    }

    /// The first time `deploy` has just made an empty one.
    fn before(&self, name: &str, _: &str, _: &str, _: &[(String, String)]) -> (String, String) {
        (String::new(), name.to_string())
    }

    /// Hashed twice: it combines the hashes of several values by XOR, so that two columns would always move together.
    fn dice(&self, of: &str, salt: &str, n: usize) -> String {
        format!("CAST(hash(hash({of}, '{salt}')) % {n} AS INTEGER)")
    }

    fn numbers(&self, name: &str, n: usize) -> String {
        format!("(SELECT unnest(range({n})) AS {name})")
    }

    fn given(&self, name: &str, cells: &[Cell], rows: &[(usize, Vec<String>)], now: &str) -> String {
        if rows.is_empty() {
            let cols: Vec<String> = cells.iter().map(|c| format!("{} AS {}", if c.clock { format!("TIMESTAMP '{now} 08:00:00'") } else { c.values[0].clone() }, q(&c.name))).collect();
            return format!("CREATE TEMP TABLE {name} AS\nSELECT * FROM (SELECT 0 AS w__, {}) AS none WHERE w__ < 0;\n", cols.join(", "));
        }
        // nothing has a type too
        let value = |(v, c): (&String, &Cell)| if v == "NULL" { format!("nullif({0}, {0})", c.values[0]) } else { v.clone() };
        let lines: Vec<String> = rows.iter().map(|(w, row)| format!("({w}, {})", row.iter().zip(cells).map(value).collect::<Vec<_>>().join(", "))).collect();
        format!("CREATE TEMP TABLE {name} AS\nSELECT * FROM (VALUES\n{}) AS v(w__, {});\n", lines.join(",\n"), cells.iter().map(|c| q(&c.name)).collect::<Vec<_>>().join(", "))
    }
}

fn forget(name: &str) -> String {
    format!("DELETE FROM {HOUSE}.made WHERE name = '{name}';\n")
}
