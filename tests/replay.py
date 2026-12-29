"""Does dbt agree? Takes the examples of a report and more databases and runs drawn by lot, and lets dbt do the same on its own.

    python tests/replay.py PROJECT [SAMPLES]

For each of them it writes a copy of the model and of everything before it, fills the tables that they read, and compares what dbt builds with
what sin said. PROJECT is a dbt project that is ready for sin. It needs sin on the PATH or in SIN, and in the same Python dbt-duckdb or, for a
project on ClickHouse, what serve.py needs.
"""

import collections, concurrent.futures, contextlib, decimal, json, multiprocessing, os, pathlib, re, shutil, subprocess, sys, tempfile, threading

import duckdb, yaml

SETTINGS = ["materialized", "unique_key", "incremental_strategy", "full_refresh", "on_schema_change", "meta"]
THRESHOLDS = ["severity", "warn_if", "error_if", "fail_calc", "limit", "where"]
SEEDS = ["column_types", "delimiter", "quote_columns"]
INNER = r"(?:[^()]|\([^()]*\))*"
# these macros ask DuckDB how many days there are while dbt compiles, and tomorrow that is another number
CALENDARS = r"\b(date_spine|get_base_dates|get_date_dimension)\s*\("
FILE = rf"\b(?:read_\w+|\w+_scan)\s*\({INNER}NAME{INNER}\)|'[^']*NAME'"


MACROS = """
{% macro ref() %}
  {%- set version = kwargs.get("v", kwargs.get("version")) -%}
  {{ return(the_copy_of(varargs[-1] ~ ("" if version is none else ".v" ~ version))) }}
{% endmacro %}

{% macro source(schema, table) %}{{ return(the_copy_of(schema ~ "." ~ table)) }}{% endmacro %}

{# what has no copy is not read, but only named in a comment #}
{% macro the_copy_of(name) %}
  {%- set to = var("copies").get(model.name.split("__")[0], {}).get(name) -%}
  {{ return(api.Relation.create(identifier=name) if to is none else builtins.source(*to) if to | length == 2 else builtins.ref(*to)) }}
{% endmacro %}

{% macro generate_schema_name(custom_schema_name, node) %}{{ var("places").get(node.name, [target.schema])[0] }}{% endmacro %}
{% macro generate_alias_name(custom_alias_name, node) %}{{ var("places").get(node.name, ["", node.name])[1] }}{% endmacro %}
{% macro generate_database_name(custom_database_name, node) %}{{ target.database }}{% endmacro %}

{# nobody wants a hook to export rows that are made up #}
{% macro run_hooks(hooks, inside_transaction=True) %}{% endmacro %}
"""
REPLACED = r"\{%-?\s*macro\s+(default__|duckdb__)?(ref|source|run_hooks|generate_(schema|alias|database)_name)\s*\(.*?endmacro\s*-?%\}"


class Copies:
    """A dbt project with one copy of a model, and of what is before it, for every sample. Macros give every copy its own names for the tables."""

    CLOCK = {
        r"\bcurrent_date\b(\s*\(\s*\))?": "date '@today'",
        r"\btoday\s*\(\s*\)": "date '@today'",
        r"\b(now|get_current_timestamp|transaction_timestamp)\s*\(\s*\)|\bcurrent_timestamp\b": "timestamptz '@today 12:00:00+00'",
        r"\bcurrent_localtimestamp\s*\(\s*\)|\blocaltimestamp\b": "timestamp '@today 12:00:00'",
    }
    # a file cannot be written by all copies, and in memory there are no partitions
    LEFT_OUT = r"\bpartition(ed)?_by\s*=\s*(\{[^}]*\}|\[[^]]*\]|'[^']*'|\"[^\"]*\")\s*,?"
    SETTINGS = SETTINGS

    def __init__(self, project, room):
        self.project, self.room, self.db = project, pathlib.Path(room), pathlib.Path(room) / "replay.duckdb"
        self.manifest = json.loads((project / "target/manifest.json").read_text())
        catalog = json.loads((project / "target/catalog.json").read_text())
        self.nodes = self.manifest["nodes"] | self.manifest["sources"]
        known = (catalog["nodes"] | catalog["sources"]).items()
        self.kinds = {self.name(i): {folded(c["name"]): c["type"] for c in n["columns"].values()} for i, n in known if i in self.nodes}
        settings = yaml.safe_load((project / "dbt_project.yml").read_text())
        self.settings = {k: v for k, v in settings.items() if k not in ("on-run-start", "on-run-end") and not k.endswith(("-path", "-paths", "-targets"))}
        [(self.room / folder).mkdir() for folder in ("models", "seeds", "macros", "tests")]
        copied = [(path, f"macros/{i}") for i, path in enumerate(settings.get("macro-paths", ["macros"]))]
        copied += [(f"{path}/generic", f"tests/generic/{i}") for i, path in enumerate(settings.get("test-paths", ["tests"]))]
        copied += [(name, name) for name in ["dbt_packages", "packages.yml", "dependencies.yml", "package-lock.yml"]]
        for part, to in copied:
            if (project / part).is_dir():
                shutil.copytree(project / part, self.room / to, symlinks=part == "dbt_packages")
            elif (project / part).exists():
                shutil.copy(project / part, self.room / to)
        for path in (self.room / "macros").rglob("*.sql"):
            path.write_text(re.sub(REPLACED, "", path.read_text(), flags=re.S))
        (self.room / "macros/names_of_the_copies.sql").write_text(MACROS)
        output = self.output(settings["profile"])
        (self.room / "profiles.yml").write_text(yaml.safe_dump({settings["profile"]: {"target": "replay", "outputs": {"replay": output}}}))
        self.lists, self.asked, self.sql, self.copies, self.places = collections.defaultdict(list), {}, {}, {}, {}

    def output(self, profile):
        """Where dbt builds the copies."""
        return {"type": "duckdb", "path": str(self.db), "threads": 1, "settings": {"TimeZone": "UTC"}}

    def name(self, node):
        """What sin calls it."""
        n = self.nodes[node]
        if n["resource_type"] == "source":
            return f"{n['source_name']}.{n['name']}"
        return n["name"] if n.get("version") is None else f"{n['name']}.v{n['version']}"

    def called(self, node):
        """What `ref` or `source` calls it. Without a version, the name stands for the latest one."""
        n = self.nodes[node]
        return {self.name(node)} | ({n["name"]} if n["resource_type"] != "source" and n.get("version") == n.get("latest_version") else set())

    def place(self, k, name):
        """The schema and the table for the rows of an input. The table keeps its name, because the SQL may say `customers.country`."""
        node = next((n for i, n in self.nodes.items() if self.name(i) == name), None)
        if not node:
            return f"in_{k}", re.sub(r"\W", "_", name)
        return f"in_{k}_{node['schema']}", node.get("identifier") or node["alias"]

    def stand(self, i, inputs):
        """The node that stands for this one: two sources can be the same table, and a model or a seed can make what a source names."""
        place = self.nodes[i].get("relation_name")
        same = [j for j, n in self.nodes.items() if place and n.get("relation_name") == place]
        return next((j for j in same if self.name(j) in inputs or self.nodes[j]["resource_type"] != "source"), i)

    def before(self, node, inputs):
        """The model and everything before it, as far as the tables that sin made up. dbt also counts what is only named in a comment."""
        found, todo = {}, [node]
        while todo:
            i = self.stand(todo.pop(), inputs)
            if i not in found and self.name(i) not in inputs:
                found[i] = None
                sql = re.sub(r"--[^\n]*|/\*.*?\*/", "", self.nodes[i].get("compiled_code") or "", flags=re.S)
                todo += [p for p in self.nodes[i].get("depends_on", {}).get("nodes", []) if (self.nodes[p].get("relation_name") or "") in sql]
        return list(found)

    def described(self, call):
        """The columns of something that DuckDB can read."""
        with duckdb.connect() as db:
            db.execute(f"set file_search_path = {text(str(self.project))}")
            return {folded(c): kind for c, kind, *_ in db.execute(f"describe select * from {call}").fetchall()}

    def file(self, name, chain):
        """The SQL that reads a file, as a pattern. Sometimes only a test reads it."""
        pattern = FILE.replace("NAME", re.escape(name))
        if name not in self.kinds:
            call = next(found[0] for i in [*chain, *self.nodes] if (found := re.search(pattern, self.nodes[i].get("compiled_code") or "")))
            self.kinds[name] = self.described(call)
        return pattern

    def add(self, k, model, tables, left_out=()):
        """Writes copy number `k`, without the tests that sin has left out: dbt would build nothing behind one that fails."""
        node = next(i for i, n in self.nodes.items() if n["resource_type"] == "model" and self.name(i) == model)
        inputs = {t["table"] for t in tables}
        chain = self.before(node, inputs)
        files = {name: self.file(name, chain) for name in inputs - {self.name(i) for i in self.nodes}}
        # the file of a source, which a model can also read without naming the source
        paths = {self.name(i): re.search(r"\w\(\s*'([^']+)'", n.get("relation_name") or "") for i, n in self.nodes.items()}
        files |= {name: FILE.replace("NAME", re.escape(path[1])) for name, path in paths.items() if path and name in inputs}
        copy = lambda i: f"c{k}__{self.name(i).replace('.', '_')}"
        stands = {i: self.stand(i, inputs) for i, n in self.nodes.items() if n["resource_type"] in ("model", "seed", "snapshot", "source")}
        self.copies[f"c{k}"] = names = {}
        for i, s in stands.items():
            if s in chain or self.name(s) in inputs:
                to = [copy(s)] if s in chain else list(self.place(k, self.name(s)))
                names.update({name: to for name in self.called(i) | {".".join(to)}})
        names.update({".".join(self.place(k, name)): list(self.place(k, name)) for name in files})

        def moved(call):
            """What the arguments of a test call `ref('customers')`: dbt reads those without the macros of the project."""
            said, version = re.findall(r"(?<![=\s])\s*['\"]([^'\"]+)['\"]", call[2]), re.search(r"\bv(?:ersion)?\s*=\s*['\"]?(\w+)", call[2])
            to = names.get(".".join(said) if call[1] == "source" else said[-1] + (f".v{version[1]}" if version else ""))
            return f"{'source' if len(to) == 2 else 'ref'}({str(to)[1:-1]})" if to else call[0]

        def filled(n):
            """The SQL of a node, with tables in the place of files. If a macro names a file or makes a calendar, only what dbt has compiled says which."""
            sql, compiled = n["raw_code"], n.get("compiled_code") or ""
            if re.search(CALENDARS, sql) or any(re.search(pattern, compiled) and not re.search(pattern, sql) for pattern in files.values()):
                sql = compiled
                for i in n["depends_on"]["nodes"]:
                    if self.nodes[i].get("relation_name"):
                        sql = sql.replace(self.nodes[i]["relation_name"], f"{{{{ the_copy_of('{self.name(i)}') }}}}")
            for name, pattern in files.items():
                sql = re.sub(pattern, "{{{{ source('{}', '{}') }}}}".format(*self.place(k, name)), sql)
            return sql

        tests = collections.defaultdict(list)
        for i, n in self.nodes.items():
            reads = [r for r in n.get("depends_on", {}).get("nodes", [])]
            if n["resource_type"] != "test" or n["name"] in left_out or not reads:
                continue
            if not all(stands[r] in chain or self.name(stands[r]) in inputs for r in reads):
                continue
            code = filled(n)
            # sin has the contents of another file only where it tells what this test says
            if re.search(FILE.replace("NAME", ""), code):
                continue
            name = f"c{k}__t{len(self.asked)}"
            meta, limits = n.get("test_metadata"), {key: n["config"][key] for key in THRESHOLDS if n["config"].get(key) is not None}
            on = meta and (n.get("attached_node") or next(r for r in reads if self.nodes[r]["name"] in str(meta["kwargs"]["model"])))
            on = on and stands[on]
            own = node in ([on] if meta else [stands[r] for r in reads])
            self.asked[name] = (k, n["name"], own and n["config"]["severity"].lower() == "warn")
            if not meta:
                (self.room / f"tests/{name}.sql").write_text(code)
                self.lists["data_tests"].append({"name": name, "config": limits})
                continue
            given = {key: v for key, v in meta["kwargs"].items() if key not in ("model", "column_name")}
            given = {key: re.sub(r"\b(ref|source)\(([^()]*)\)", moved, v) if isinstance(v, str) else v for key, v in given.items()}
            kind = ".".join(filter(None, [meta.get("namespace"), meta["name"]]))
            tests[on].append((meta["kwargs"].get("column_name"), {kind: {"name": name, "arguments": given, "config": limits}}))

        def described(i, name, more):
            columns = collections.defaultdict(list)
            [columns[c].append(t) for c, t in tests[i] if c]
            return {"name": name, "columns": [{"name": c, "data_tests": t} for c, t in columns.items()], "data_tests": [t for c, t in tests[i] if not c], **more}

        for i in chain:
            n = self.nodes[i]
            path = self.room / (n["resource_type"] + "s") / n["path"]
            path.parent.mkdir(parents=True, exist_ok=True)
            # two ephemeral models with the same alias are one for dbt 2
            alias = copy(i) if n["config"]["materialized"] == "ephemeral" else n["alias"]
            self.places[copy(i)] = f"copy_{k}_{n['schema']}", alias
            config = {key: n["config"][key] for key in self.SETTINGS + SEEDS if n["config"].get(key) is not None}
            if n["resource_type"] == "model":
                config["contract"] = {"enforced": False}
            # all copies would write the same file
            config["materialized"] = config["materialized"].replace("external", "table")
            if n["resource_type"] == "seed":
                shutil.copy(self.project / n["original_file_path"], path.with_name(f"{copy(i)}.csv"))
            else:
                sql = re.sub(r"(materialized\s*=\s*['\"])external", r"\1table", filled(n))
                sql = re.sub(self.LEFT_OUT, "", sql) if self.LEFT_OUT else sql
                for clock, still in self.CLOCK.items():
                    sql = re.sub(clock, still, sql, flags=re.I)
                self.sql[path.with_name(f"{copy(i)}.sql")] = (k, sql)
            self.lists[n["resource_type"] + "s"].append(described(i, copy(i), {"config": config}))
        made_up = {self.name(i): i for i in self.nodes if self.name(i) in inputs}
        sources = collections.defaultdict(list)
        for name in sorted(inputs):
            if name not in self.kinds:
                self.kinds[name] = self.described(self.nodes[made_up[name]]["relation_name"])
            schema, table = self.place(k, name)
            sources[schema].append(described(made_up.get(name), table, {}))
        self.lists["sources"] += [{"name": schema, "tables": tables} for schema, tables in sources.items()]

    def write(self, days):
        """All files, with the clock at noon of a day for each copy."""
        self.settings["vars"] = (self.settings.get("vars") or {}) | {"copies": self.copies, "places": {name: list(at) for name, at in self.places.items()}}
        (self.room / "dbt_project.yml").write_text(yaml.safe_dump(self.settings))
        (self.room / "models/replay.yml").write_text(yaml.safe_dump({"version": 2, **self.lists}, sort_keys=False))
        for path, (k, sql) in self.sql.items():
            path.write_text(sql.replace("@today", days[k]))

    def fill(self, contents):
        """Puts rows into the tables: {copy: tables}."""
        with duckdb.connect(str(self.db)) as db:
            db.execute("set timezone = 'UTC'; begin")
            for k, tables in contents.items():
                for t in tables:
                    kinds, (schema, table) = self.kinds[t["table"]], self.place(k, t["table"])
                    name = f"{quoted(schema)}.{quoted(table)}"
                    db.execute(f"create schema if not exists {quoted(schema)}")
                    db.execute(f"create or replace table {name} ({', '.join(f'{quoted(c)} {kind}' for c, kind in kinds.items())})")
                    for row in t["rows"]:
                        # DuckDB makes a map out of JSON, but not out of a text
                        cells = [f"cast({f'cast({text(row.get(c))} as json)' if 'MAP(' in kind else text(row.get(c))} as {kind})" for c, kind in kinds.items()]
                        db.execute(f"insert into {name} values ({', '.join(cells)})")
            db.execute("commit")

    def dbt(self, *args):
        dbt = pathlib.Path(sys.executable).with_name("dbt")
        run = subprocess.run([dbt, "--quiet", "--no-version-check", *args, "--profiles-dir", "."], cwd=self.room, capture_output=True, text=True, stdin=subprocess.DEVNULL)
        path = self.room / "target/run_results.json"
        if not path.exists():
            sys.exit(f"dbt did not run:\n{run.stdout[-3000:]}\n{run.stderr[-3000:]}")
        results = {r["unique_id"].split(".")[2]: r for r in json.loads(path.read_text())["results"]}
        self.said = {name: r["message"] for name, r in results.items() if r["status"] == "error"}
        return {name: r["status"] for name, r in results.items()}

    def compare(self, tables, parts=()):
        """The numbers of the copies in which dbt built something else than sin said, and what: {copy: table}. Of `parts` sin gives some columns only."""
        found = {}
        with duckdb.connect(str(self.db)) as db:
            db.execute("set timezone = 'UTC'")
            known = set(db.execute("select table_schema, table_name from information_schema.tables").fetchall())
            for k, table in tables.items():
                place = self.places[f"c{k}__{table['table'].replace('.', '_')}"]
                if place not in known:
                    found[k] = "nothing"
                    continue
                name = ".".join(map(quoted, place))
                kinds = {folded(c): kind for c, kind, *_ in db.execute(f"describe {name}").fetchall()}
                built = [dict(zip(kinds, row)) for row in db.execute(f"select columns(*)::varchar from {name}").fetchall()]
                told = [{folded(c): v for c, v in row.items()} for row in table["rows"]]
                if k in parts and told:
                    built = [{c: row.get(c) for c in told[0]} for row in built]
                if same(built, kinds) != same(told, kinds):
                    found[k] = built
        return found


    def close(self):
        pass


class Clicks(Copies):
    """The same with dbt-clickhouse. The engine runs in this process, so there is no server."""

    CLOCK = {
        r"\b(today|curdate|current_date)\s*\(\s*\)": "toDate('@today')",
        r"\byesterday\s*\(\s*\)": "(toDate('@today') - 1)",
        r"\b(now|current_timestamp)\s*\(\s*\)": "toDateTime('@today 12:00:00')",
        r"\bnow64\s*\(\s*\)": "toDateTime64('@today 12:00:00', 3)",
        r"\bnow64\s*\(\s*(\d)\s*\)": r"toDateTime64('@today 12:00:00', \1)",
    }
    LEFT_OUT = None
    SETTINGS = [*SETTINGS, "engine", "order_by", "primary_key", "partition_by", "settings", "query_settings", "event_time", "begin", "batch_size"]
    ROWS = "JSONCompactEachRow settings output_format_json_quote_64bit_integers = 1, output_format_json_quote_decimals = 1, " + \
        "output_format_json_quote_denormals = 1, output_format_json_named_tuples_as_objects = 0"

    def output(self, profile):
        import serve

        self.server = serve.Server(str(self.room / "clickhouse"))
        self.engine = serve.chdb.connect(self.server.folder)
        self.engine.query("set allow_suspicious_low_cardinality_types = 1")
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        path = pathlib.Path(os.environ.get("DBT_PROFILES_DIR", self.project)) / "profiles.yml"
        given = yaml.safe_load(path.read_text())[profile] if path.exists() else {"target": "", "outputs": {}}
        kept = {key: v for key, v in given["outputs"].get(given["target"], {}).items() if key in ("custom_settings", "use_lw_deletes")}
        place = {"driver": "http", "host": "127.0.0.1", "port": self.server.server_port, "user": "default", "password": "", "schema": "replay"}
        return {"type": "clickhouse", **place, "threads": 1, **kept}

    def close(self):
        self.server.shutdown()
        [session.engine.close() for session in self.server.sessions.values()]
        self.engine.close()

    def asks(self, sql):
        """The rows that a query gives."""
        return [json.loads(line) for line in self.engine.query(f"{sql} format {self.ROWS}").bytes().splitlines()]

    def fill(self, contents):
        for k, tables in contents.items():
            for t in tables:
                node = next(n for i, n in self.nodes.items() if self.name(i) == t["table"])
                kinds, (schema, table) = self.kinds[t["table"]], self.place(k, t["table"])
                name, config = f"{quoted(schema)}.{quoted(table)}", node["config"] | (node.get("meta") or {}).get("heresy", {})
                listed = lambda key: ", ".join(config[key]) if isinstance(config.get(key), list) else config.get(key)
                engine = f"engine = {config.get('engine') or 'MergeTree'} order by ({listed('order_by') or 'tuple()'})"
                engine += f" partition by ({listed('partition_by')})" if config.get("partition_by") else ""
                engine += " settings allow_nullable_key = 1"
                self.engine.query(f"create database if not exists {quoted(schema)}")
                self.engine.query(f"create or replace table {name} ({', '.join(f'{quoted(c)} {kind}' for c, kind in kinds.items())}) {engine}")
                if t["rows"]:
                    rows = [", ".join(clicked(row.get(c), kind) for c, kind in kinds.items()) for row in t["rows"]]
                    self.engine.query(f"insert into {name} select * from ({' union all '.join('select ' + row for row in rows)})")

    def compare(self, tables, parts=()):
        found = {}
        known = {(schema, table): engine for schema, table, engine in self.asks("select database, name, engine from system.tables")}
        for k, table in tables.items():
            place = self.places[f"c{k}__{table['table'].replace('.', '_')}"]
            if place not in known:
                found[k] = "nothing"
                continue
            name = ".".join(map(quoted, place))
            kinds = dict(self.asks(f"select name, type from system.columns where database = {text(place[0])} and table = {text(place[1])} order by position"))
            # sin says what is there after ClickHouse has merged the parts
            last = " final" if known[place].startswith("Replacing") else ""
            columns = ", ".join(f"toTimeZone({quoted(c)}, 'UTC')" if "DateTime" in kind and "(" not in kind.split("DateTime")[0].replace("Nullable(", "") else quoted(c) for c, kind in kinds.items())
            built = [dict(zip(kinds, row)) for row in self.asks(f"select {columns} from {name}{last}")]
            meant_ = lambda rows, told: collections.Counter(
                tuple(sorted((c, repr(meant(from_duck(v, kinds[c]) if told else v, kinds[c]))) for c, v in row.items() if c in kinds)) for row in rows)
            told = table["rows"]
            if k in parts and told:
                built = [{c: row.get(c) for c in told[0]} for row in built]
            if meant_(built, False) != meant_(told, True) or (told and set(told[0]) - set(kinds)):
                found[k] = built
        return found


def apart(kind):
    """`Map(String, Array(UInt8))` as its name and its parts."""
    name, _, inner = kind.partition("(")
    parts, depth, quote, start = [], 0, False, 0
    for at, c in enumerate(inner):
        quote ^= c == "'" and inner[at - 1] != "\\"
        depth += 0 if quote else (c == "(") - (c == ")")
        if (c == "," and depth == 0 and not quote) or depth < 0:
            parts.append(inner[start:at].strip())
            start = at + 1
    return name, parts


def inside(kind):
    """The parts of a tuple, with their names. Without names they have numbers."""
    named = [re.match(r"([A-Za-z_]\w*|`[^`]+`) (.+)", part, re.S) for part in apart(kind)[1]]
    return {m[1].strip("`") if m else str(i): m[2] if m else part for i, (m, part) in enumerate(zip(named, apart(kind)[1]), 1)}


def nested(kind):
    """How DuckDB writes such a value, with texts for whatever is in it."""
    name, parts = apart(kind)
    if name in ("Nullable", "LowCardinality", "SimpleAggregateFunction"):
        return nested(parts[-1])
    if name == "Array":
        return nested(parts[0]) + "[]"
    if name == "Map":
        return f"map({nested(parts[0])}, {nested(parts[1])})"
    if name == "Tuple":
        return "struct(" + ", ".join(f"{quoted(c)} {nested(part)}" for c, part in inside(kind).items()) + ")"
    return "varchar"


def from_duck(value, kind):
    """What a text of DuckDB says: lists for arrays, and dicts for maps and tuples."""
    as_ = nested(kind)
    if value is None or as_ == "varchar":
        return value
    return duckdb.execute(f"select cast(? as {as_})", [value]).fetchone()[0]


def clicked(value, kind):
    """A value that DuckDB has written, for ClickHouse. All its times are in UTC."""
    def written(v, kind):
        name, parts = apart(kind)
        if v is None:
            return "NULL"
        if name in ("Nullable", "LowCardinality", "SimpleAggregateFunction"):
            return written(v, parts[-1])
        if name == "Array":
            return "[" + ", ".join(written(x, parts[0]) for x in v) + "]"
        if name == "Map":
            return "map(" + ", ".join(f"{written(key, parts[0])}, {written(x, parts[1])}" for key, x in v.items()) + ")"
        if name == "Tuple":
            return "tuple(" + ", ".join(written(v[c], part) for c, part in inside(kind).items()) + ")"
        return cast(text(v), re.sub(r"'.*'", "'UTC'", kind) if name.startswith("DateTime") else kind)

    cast = lambda v, kind: f"cast({v}, {text(kind)})"
    return cast(written(from_duck(value, kind), kind), re.sub(r"(DateTime(?:64)?\((?:\d+, )?)'[^']*'", r"\1'UTC'", kind))


def meant(v, kind):
    """The same for the same value, whichever engine has written it."""
    name, parts = apart(kind)
    if v is None:
        return None
    if name in ("Nullable", "LowCardinality", "SimpleAggregateFunction"):
        return meant(v, parts[-1])
    if name == "Array":
        return [meant(x, parts[0]) for x in v]
    if name == "Map":
        return sorted((meant(key, parts[0]), meant(x, parts[1])) for key, x in v.items())
    if name == "Tuple":
        return [meant(x, part) for x, part in zip(v.values() if isinstance(v, dict) else v, inside(kind).values())]
    if name in ("Float32", "Float64"):
        return f"{float(v):.{5 if name == 'Float32' else 11}e}".replace("-0.", "0.")
    if re.match("U?Int|Decimal", name):
        return format(decimal.Decimal(str(v)).normalize(), "f")
    if name == "Bool":
        return str(v).lower() in ("true", "1")
    return re.sub(r"\.?0+$", "", str(v)) if name.startswith("DateTime") and "." in str(v) else str(v)


def folded(name):
    """As DuckDB does it: `Ř` and `ř` are two letters."""
    return re.sub("[A-Z]", lambda m: m[0].lower(), name)


def same(rows, kinds):
    """Rows as something that can be compared: their order does not count, and a float counts to the twelfth digit."""
    cell = lambda c, v: f"{float(v):.11e}" if v is not None and kinds.get(c) in ("DOUBLE", "FLOAT") else v
    return collections.Counter(tuple(sorted((c, cell(c, v)) for c, v in row.items())) for row in rows)


def quoted(name):
    return '"' + name.replace('"', '""') + '"'


def text(value):
    return "null" if value is None else "'" + value.replace("'", "''") + "'"


@contextlib.contextmanager
def copies_in(project):
    """A new project for copies, in a folder that goes away."""
    adapter = json.loads((project / "target/manifest.json").read_text())["metadata"]["adapter_type"]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as room:
        copies = {"duckdb": Copies, "clickhouse": Clicks}[adapter](project, room)
        yield copies
        copies.close()


def databases(project, samples):
    """Does dbt build the same rows, and do the same tests fail?"""
    with copies_in(project) as copies:
        for k, (model, d) in enumerate(samples):
            copies.add(k, model, d["tables"], d["left_out"])
        copies.write([d["day"] for _, d in samples])
        copies.fill({k: d["tables"] for k, (_, d) in enumerate(samples)})
        status = copies.dbt("build")
        built = copies.compare({k: d["result"] for k, (_, d) in enumerate(samples)})
        wrong = [{"model": samples[k][0], "database": samples[k][1], "dbt": rows} for k, rows in built.items()]
        wrong += [{"model": name, "database": {}, "dbt": said} for name, said in copies.said.items() if name in copies.places]
        judged = 0
        for name, (k, test, soft) in copies.asked.items():
            # an example is about one test, and what the others do there is not told
            if test != samples[k][1].get("about", test):
                continue
            judged += 1
            # that a test stops by itself was told as well
            if test in samples[k][1]["stops"] and status.get(name) == "error":
                continue
            # a test of the model that can only warn fails if it does. Another one fails with an error, and a test on the way may warn
            good = ("pass",) if soft else ("pass", "warn")
            if (status.get(name) not in good) != (test in samples[k][1]["fails"]):
                wrong.append({"model": samples[k][0], "test": test, "database": samples[k][1], "dbt": copies.said.get(name, status.get(name))})
        shown = sum("about" in d for _, d in samples)
        return {"databases": len(samples), "of them shown": shown, "tests": judged, "of them fail": sum(len(d["fails"]) for _, d in samples)}, wrong


def runs(project, samples):
    """Is the table the same after the second run, and after a full refresh? And does the second run stop only where sin says so?"""
    with copies_in(project) as copies:
        wrong = []
        for k, (model, x) in enumerate(samples):
            copies.add(k, model, x["before"])
        copies.write([x["days"][0] for _, x in samples])
        copies.fill({k: x["before"] for k, (_, x) in enumerate(samples)})
        copies.dbt("build", "--exclude-resource-type", "test")
        copies.write([x["days"][1] for _, x in samples])
        copies.fill({k: x["after"] for k, (_, x) in enumerate(samples)})
        for args, key in [(["run"], "result"), (["run", "--full-refresh"], "full_refresh")]:
            status = copies.dbt(*args)
            built = copies.compare({k: x[key] for k, (_, x) in enumerate(samples)}, [k for k, (_, x) in enumerate(samples) if "shown" in x])
            for k, (model, x) in enumerate(samples):
                stopped = status.get(f"c{k}__{model.replace('.', '_')}") == "error"
                if k in built or stopped != (key == "result" and x.get("stops", False)):
                    wrong.append({"model": model, "after": key, "run": x, "stopped": stopped, "dbt": built.get(k)})
        harm = sum(x["result"]["rows"] != x["full_refresh"]["rows"] for _, x in samples)
        shown, stop = sum("shown" in x for _, x in samples), sum(x.get("stops", False) for _, x in samples)
        return {"runs": len(samples), "of the runs shown": shown, "of the runs leave a wrong table": harm, "of the runs stop": stop}, wrong


def main(project, samples=10, models=(), jobs=int(os.environ.get("REPLAY_JOBS", 6))):
    project = pathlib.Path(project).resolve()
    sin = [os.environ.get("SIN", "sin"), "check", *models, "--target", str(project / "target"), "--json", "--samples", str(samples)]
    answer = json.loads(subprocess.run(sin, capture_output=True, text=True, stdin=subprocess.DEVNULL, check=False).stdout)
    reports, tasks, wrong = answer["models"], [], []
    missed = {n["model"] for n in answer["not_checked"]} - {r["model"] for r in reports}
    counts = collections.Counter({"models": len(reports), "not checked by sin": len(missed)})
    tests = {n["name"] for n in json.loads((project / "target/manifest.json").read_text())["nodes"].values() if n["resource_type"] == "test"}
    for r in reports:
        told = {"day": r["samples"]["day"], "left_out": r["samples"]["left_out"] + [n["about"] for n in r["not_checked"]], "stops": [t["test"] for t in r["tests_that_stop"]]}
        [x.update(told) for x in r["samples"]["databases"]]
        # where the next run stops the table stays as it is, although nothing happens in between
        if (r["runs"] or {}).get("stops"):
            still = lambda d: {"event": "nothing", "stops": True, "before": d["tables"], "after": d["tables"], "result": d["result"], "full_refresh": d["result"]}
            r["samples"]["runs"] = [still(d) | {"days": [d["day"]] * 2} for d in r["samples"]["databases"]]
        # where the order of the rows decides there are two results, and dbt may give either
        claims, events = [[c for c in found if c["example"]] for found in (r["claims"], (r["runs"] or {}).get("events", []))]
        counts["examples left out, because the order of the rows decides"] += sum(c["example"]["other"] is not None for c in claims + events)
        for claim, shown in [(c, c["example"]) for c in claims if not c["example"]["other"]]:
            fails = [claim["about"]] if claim["about"] in tests else []
            r["samples"]["databases"].append({"about": claim["about"], "tables": shown["tables"], "result": shown["result"], "fails": fails, **told})
        for shown in [e["example"] for e in events if not e["example"]["other"]]:
            run = {"before": shown["tables"], "stops": bool(shown["stops"]), "days": shown["days"] or [told["day"]] * 2}
            r["samples"]["runs"].append({"shown": True, **shown, **run})
    for work, key in [(databases, "databases"), (runs, "runs")]:
        every = [(r["model"], x) for r in reports for x in r["samples"][key]]
        tasks += [(work, every[i::jobs]) for i in range(jobs) if every[i::jobs]]
    # a process can have only one ClickHouse
    with concurrent.futures.ProcessPoolExecutor(jobs, multiprocessing.get_context("spawn"), max_tasks_per_child=1) as pool:
        for done in [pool.submit(work, project, some) for work, some in tasks]:
            count, bad = done.result()
            counts.update(count)
            wrong += bad
    return counts, wrong


if __name__ == "__main__":
    counts, wrong = main(sys.argv[1], *map(int, sys.argv[2:3]), models=sys.argv[3:])
    for w in wrong[:5]:
        print(json.dumps(w, indent=1))
    print(", ".join(f"{n} {what}" for what, n in counts.items()) + f": dbt disagrees {len(wrong)} times")
    sys.exit(bool(wrong))
