"""Stories about the engine's own words: its functions, its types, its SQL, its tables. Whatever the engine can do must be possible to write,
and it must be kept up to date like everything else.

native.py <duck|click> [word in the name]
"""
from stories import engine, main, rows, story, table

C, D = ("click",), ("duck",)
A, B = "2026-03-01 10:00:00", "2026-03-02 10:00:00"

SALES = "source raw.sales { id int  shop int  day date  amount decimal [EUR]  stamp time  arrives by stamp }\n"
KEYED = SALES.replace("arrives by", "key id  arrives by")
SALES_T = table("sales", id="int", shop="int", day="date", amount="dec", stamp="time")
FIRST = SALES_T + rows("sales", *[(i, i % 3, f"2026-02-{1 + i % 4:02}", (i * 37) % 101 + 0.25, A) for i in range(40)])
LATE = rows("sales", (3, 0, "2026-02-04", 900.5, B), (77, 1, "2026-02-01", 0.75, B))
NEWEST = "(select id, argMax(shop, stamp) as shop, argMax(day, stamp) as day, argMax(amount, stamp) as amount from raw.sales group by id)" if engine == "click" else "(select id, arg_max(shop, stamp) as shop, arg_max(day, stamp) as day, arg_max(amount, stamp) as amount from raw.sales group by id)"

# ---------------------------------------------------------------- functions
story("a quantile has a unit and follows late rows", SALES + """
each sale is one id in raw.sales latest by stamp { time day
  measure p90    = click.quantileExact(0.9)(amount) [EUR]
  measure high   = click.quantileExactIf(0.5)(amount, shop > 0) [EUR]
  measure ids int = click.uniqExact(id)
  measure best text = click.argMax(id, amount) }
table mart.daily = p90, high, ids by day
table mart.shops = p90 by shop having p90 > 50""",
      ("load", FIRST), ("refresh", None),
      ("load", LATE), ("refresh", "mart_daily"),
      ("alike", "select day, p90, high, ids from mart.daily order by day", f"select day, quantileExact(0.9)(amount), quantileExactIf(0.5)(amount, shop > 0), toInt64(uniqExact(id)) from {NEWEST} group by day order by day"),
      ("alike", "select shop, p90 from mart.shops order by shop", f"select shop, quantileExact(0.9)(amount) as p from {NEWEST} group by shop having p > 50 order by shop"), ("still", None), on=C)
story("a median of DuckDB", SALES + """
each sale is one id in raw.sales latest by stamp { time day
  measure middle = duck.median(amount) [EUR]
  measure p90    = duck.quantile_disc(amount, 0.9) [EUR]
  measure all_shops text[] = duck\"\"\"list_sort(list(distinct {shop}))\"\"\" }
table mart.daily = middle, p90 by day
table mart.lists = all_shops by day""",
      ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None),
      ("alike", "select day, middle, p90 from mart.daily order by day", f"select day, median(amount), quantile_disc(amount, 0.9) from {NEWEST} group by day order by day"),
      ("alike", "select day, all_shops from mart.lists order by day", f"select day, list_sort(list(distinct shop)) from {NEWEST} group by day order by day"), ("still", None), on=D)

story("a condition and a partner that is waited for", SALES + """
source raw.shops { shop int  town text  stamp time  arrives by stamp }
each place is one shop in raw.shops latest by stamp
each sale is one id in raw.sales latest by stamp { time day  -> place(shop) or wait
  measure p50 = click.quantileExact(0.5)(amount) [EUR] where (place.town else '?') = 'x'
  measure towns int = click.uniqExact(place.town)
  measure sales = count() }
table mart.daily = p50, towns, waiting(towns) as waiting, sales by day""",
      ("load", FIRST + table("shops", shop="int", town="text", stamp="time") + rows("shops", (0, "x", A), (1, "x", A))), ("refresh", None),
      ("see", "select sum(waiting), max(towns) from mart.daily", [[13, 1]]),
      ("load", rows("shops", (2, "y", B), (1, "z", B))), ("refresh", None),
      ("alike", "select day, p50, towns, waiting, sales from mart.daily order by day", f"select day, quantileExactIf(0.5)(amount, shop = 0), 3, 0, count() from {NEWEST} group by day order by day"), on=C)

EVENTS = """
source raw.events { id int  person int  at time  tags click.Array(String)  props click.Map(String, String)  size decimal  stamp time  arrives by stamp }
"""
EVENTS_T = table("events", id="int", person="int", at="time", tags="=Array(String)", props="=Map(String, String)", size="dec", stamp="time")
def events(n, start, stamp): return "insert into raw.events select number + %d, number %% 5, toDateTime64('2026-03-01 00:00:00', 3, 'UTC') + ((number + %d) * 2711 %% 200000), arraySlice(['b', '', 'aaa', 'cc'], 1 + number %% 2, number %% 4), map('colour', ['red', 'blue'][1 + number %% 2], 'n', toString(number)), number %% 7 + 0.5, '%s' from numbers(%d);\n" % (start, start, stamp, n)
story("arrays, maps, tuples, lambdas", EVENTS + """
days in 'UTC'
each event is one id in raw.events latest by stamp { time at
  colour text = click\"\"\"{props}['colour']\"\"\"
  long click.Array(String) = click\"\"\"arraySort(t -> -length(t), arrayFilter(t -> t != '', {tags}))\"\"\"
  many bool   = click.length(tags) > 1
  n int       = click\"\"\"toInt64OrNull({props}['n'])\"\"\"
  pair click.Tuple(String, Int64) = click\"\"\"({colour}, {n} :: Int64)\"\"\"
  kind text   = click\"\"\"transform({n} % 3, [0, 1], ['zero', 'one'], 'more')\"\"\"
  measure all_tags click.Array(String) = click\"\"\"arraySort(groupUniqArrayArray({tags}))\"\"\"
  measure sizes click.Map(String, Decimal(38, 2)) = click\"\"\"sumMap(map({colour}, {size}))\"\"\"
  measure events = count() where many
  measure last_colour text = click.argMax(colour, at) }
table mart.events = id, colour, long, n, pair, kind of each event
table mart.daily = all_tags, sizes, events, last_colour by day
table mart.colours = events by colour, kind""",
      ("load", EVENTS_T + events(60, 0, A)), ("refresh", None), ("load", events(20, 50, B)), ("refresh", None),
      ("alike", "select id, colour, long, n, pair, kind from mart.events order by id", "select id, p['colour'] as colour, arraySort(t -> -length(t), arrayFilter(t -> t != '', t1)), toInt64(p['n']) as n, (colour, n), multiIf(n % 3 = 0, 'zero', n % 3 = 1, 'one', 'more') from (select id, argMax(tags, stamp) as t1, argMax(props, stamp) as p from raw.events group by id) order by id"),
      ("alike", "select day, all_tags, sizes, events, last_colour from mart.daily order by day", "select toDate(at1) as day, arraySort(groupUniqArrayArray(t1)), sumMap(map(p['colour'], s)), countIf(length(t1) > 1), argMax(p['colour'], at1) from (select id, argMax(at, stamp) as at1, argMax(tags, stamp) as t1, argMax(props, stamp) as p, argMax(size, stamp) as s from raw.events group by id) group by day order by day"),
      ("still", None), on=C)

story("columns of the engine's types in tables", EVENTS + """
source raw.people { person int  likes click.Array(String)  stamp time  arrives by stamp }
each event is one id in raw.events latest by stamp { -> one(person) or missing }
each one is one person in raw.people latest by stamp
table mart.events = id, tags, props, one.likes as likes of each event""",
      ("load", EVENTS_T + events(12, 0, A) + table("people", person="int", likes="=Array(String)", stamp="time") + rows("people", (1, ["a", "b"], A), (2, [], A))), ("refresh", None), ("load", events(3, 6, B) + rows("people", (1, ["c"], B), (3, ["x"], B))), ("refresh", None), ("still", None),
      ("alike", "select id, tags, props, likes from mart.events order by id", "select e.id, e.t, e.p, if(b.person is null, [], b.l) from (select id, argMax(tags, stamp) as t, argMax(props, stamp) as p, argMax(person, stamp) as w from raw.events group by id) as e left join (select person, argMax(likes, stamp) as l from raw.people group by person) as b on b.person = e.w order by e.id"), on=C)

# ---------------------------------------------------------------- what is refused
for what, line, rule in [
    ("a function that is given euros must say what it gives", "measure m = click.quantile(0.9)(amount)", "unit"),
    ("money of several currencies in a quantile", "measure m = click.quantile(0.9)(paid) [currency]", "currency"),
    ("a window in a value", 'v int = click"""row_number() over (order by {id})"""', "one-value"),
    ("a query in a value", 'v int = click"""(select max(id) from raw.sales)"""', "one-value"),
    ("several rows out of one value", 'v int = click"""arrayJoin([{id}, 1])"""', "one-value"),
    ("a value over many rows in a value", "v decimal = click.quantile(0.5)(amount) [EUR]", "one-value"),
]:
    story("refused: " + what, SALES.replace("shop int", "shop int  currency text  paid decimal [currency]") + "each sale is one id in raw.sales latest by stamp { time day  " + line + "  measure sales = count() }\n"
          + "table mart.t = " + ("m by day" if line.startswith("measure") else "id, v of each sale"), ("refused", rule), on=C)
story("refused: a quantile that is added up", SALES + """
each sale is one id in raw.sales latest by stamp { time day  measure p = click.quantileExact(0.9)(amount) [EUR] }
table mart.t = running(p) per year by day""", ("refused", "adds-up"), on=C)
story("refused: a function of another engine", SALES + """
each sale is one id in raw.sales latest by stamp { time day  measure p = duck.median(amount) [EUR] }
table mart.t = p by day""", ("says", "sql", "here is a function of `duck`"), on=C)

# ---------------------------------------------------------------- SQL of the engine as rows
story("SQL over a source, with a window", SALES + """
each place is one day, shop from ENGINE\"""
    with daily as (select day, shop, sum(amount) as total from raw.sales where shop > 0 group by day, shop)
    select day, shop, total, rank() over (partition by day order by total desc, shop) as place   -- a comment with a ' in it
    from daily as d
\""" { day date  shop int  total decimal [EUR]  place int } { time day  measure best = sum(total) where place = 1 }
table mart.best = best by day""".replace("ENGINE", engine),
      ("load", FIRST), ("refresh", None), ("still", None), ("load", LATE), ("refresh", "place_0"),
      ("alike", "select day, best from mart.best order by day", "select day, max(t) from (select day, shop, sum(amount) as t from raw.sales where shop > 0 group by day, shop) as d group by day order by day"))

story("SQL over things, questions and the present time", SALES + """
each sale is one id in raw.sales latest by stamp { time day  counts when shop > 0  measure revenue = sum(amount) }
each report is one day from sql \"""
    select d.day, d.revenue, (select max(sale.day) from {sale}) as last_day, cast({now} as date) as today, x.n
    from {revenue by day} as d cross join (select count(*) as n from {sale} as s) as x
\""" { day date  revenue decimal [EUR]  last_day date  today date  n int } { time day  measure r = sum(revenue)  measure ns = max(n) }
table mart.reports = day, revenue, last_day, today, n of each report""",
      ("load", FIRST), ("refresh", None, "--now=2026-03-05T08:00"), ("see", "select distinct last_day, today, n from mart.reports", [["2026-02-04", "2026-03-05", 26]]),
      ("still", None, "--now=2026-03-05T08:00"), ("refresh", "report_0", "--now=2026-03-06T08:00"), ("see", "select distinct today from mart.reports", [["2026-03-06"]]),
      ("load", LATE), ("refresh", "report_0", "--now=2026-03-06T08:00"), ("see", "select distinct n from mart.reports", [[27]]),
      ("alike", "select day, revenue from mart.reports order by day", f"select day, sum(amount) from {NEWEST} as s where shop > 0 group by day order by day"))

story("SQL that gives another type than it says", SALES + """
each place is one shop from sql \"""select shop, max(day) as last from raw.sales group by shop\""" { shop int  last int } { measure places = count() }
table mart.t = places by last""", ("load", FIRST), ("stops", "the description says int"))
story("SQL without a column that it promises", SALES + """
each place is one shop from sql \"""select shop, max(day) as last from raw.sales group by shop\""" { shop int  first date } { measure places = count() }
table mart.t = places by first""", ("load", FIRST), ("stops", "has no column `first`"))
story("SQL that does not run", SALES + """
each place is one shop from sql \"""select shop, nothing_of_this_name(day) as last from raw.sales group by shop\""" { shop int  last date } { measure places = count() }
table mart.t = places by last""", ("load", FIRST), ("stops", "the SQL of `place` does not run"))

story("rows of one value are rows of another thing", EVENTS + """
days in 'UTC'
each event is one id in raw.events latest by stamp { time at  measure events = count() }
each tagged is one id, tag from click\"""
    select distinct event.id, tag from {event} array join tags as tag where tag != ''
\""" { id int  tag text } { -> event(id)  measure uses = count() }
table mart.tags = uses by tag, event.day_of
""".replace("time at", "time at  day_of = day(at)"),
      ("load", EVENTS_T + events(60, 0, A)), ("refresh", None), ("load", events(20, 50, B)), ("refresh", "tagged_0"), ("still", None),
      ("alike", "select tag, day_of, uses from mart.tags order by tag, day_of", "select tag, toDate(a) as d, count() from (select id, argMax(at, stamp) as a, argMax(tags, stamp) as t from raw.events group by id) array join arrayDistinct(t) as tag where tag != '' group by tag, d order by tag, d"), on=C)

# ---------------------------------------------------------------- before anything runs: examples, comparing, approving
LISTS = EVENTS + """
days in 'UTC'
each event is one id in raw.events latest by stamp { time at
  short click.Array(String) = click\"\"\"arrayFilter(t -> t != 'vip', {tags})\"\"\"
  colour text = click\"\"\"{props}['colour']\"\"\"
  measure sizes click.Array(Decimal(18,6)) = click\"\"\"groupArraySorted(3)({size})\"\"\" }
each tagged is one id, tag from click\"\"\"select distinct event.id, tag from {event} array join tags as tag where tag != ''\"\"\" { id int  tag text } { -> event(id)  measure uses = count() }
table mart.short = id, short, colour of each event
table mart.colours = sizes by colour
table mart.tags = uses by tag
"""
story("a list in an example", LISTS + """
example 'who is important is not told' {
  given raw.events  id 1, tags click\"\"\"['vip', 'b']\"\"\", props click\"\"\"map('colour', 'red')\"\"\", size 7.5
  given raw.events  id 2, tags click\"\"\"[]\"\"\", props click\"\"\"map('colour', 'red')\"\"\", size 2
  then mart.short  id 1, short click\"\"\"['b']\"\"\", colour 'red'
  then mart.short  id 2, short click\"\"\"[]\"\"\", colour 'red'
  then mart.colours  colour 'red', sizes click\"\"\"[2, 7.5]\"\"\"
  then mart.tags  tag 'vip', uses 1
  then mart.tags  tag 'b', uses 1
}""", ("says", "test", "1 examples hold"), on=C)
story("a wrong list in an example", LISTS + """
example 'who is important is not told' {
  given raw.events  id 1, tags click\"\"\"['vip', 'b']\"\"\", props click\"\"\"map()\"\"\", size 7.5
  then mart.short  id 1, short click\"\"\"['vip', 'b']\"\"\", colour ''
}""", ("says", "test", "agreed", """short ["b"]"""), on=C)
story("a list in an example that is no list", LISTS + """
example 'x' { given raw.events  id 1, tags 'vip'  then mart.short nothing }""", ("refused", "`tags` of `raw.events` is click.Array(String)"), on=C)
for n, (a, b, table_, words) in enumerate([("t != 'vip'", "t != 'red'", "mart.short", "'red'"), ("['colour']", "['n']", "mart.colours, mart.short", "colour"), ("Sorted(3)", "Sorted(1)", "mart.colours", "→"), ("where tag != ''", "where tag != 'b'", "mart.tags", "→"), ("select distinct event.id", "select event.id", "mart.tags", None)]):
    story(f"what a change inside of the engine's words does {n}", [LISTS, LISTS.replace(a, b)], ("says", "same", *(["other numbers in " + table_, words] if words else ["tried"])), ("says", "review", *([words] if words else ["the same"])), on=C)
story("the same words, written otherwise", [LISTS, LISTS.replace("arrayFilter(t -> t != 'vip', {tags})", "arrayFilter(x -> not (x = 'vip'), {tags})")], ("says", "same", "tried and not proven"), on=C)

SESSION = {"click": "SET join_use_nulls = 1; CREATE OR REPLACE FUNCTION twice AS x -> x * 2;", "duck": "CREATE OR REPLACE TEMP MACRO twice(x) AS x * 2;"}[engine]
MINE = "session " + engine + '"""' + SESSION + '"""\n' + SALES + """
each sale is one id in raw.sales latest by stamp { time day
  double decimal [EUR] = ENGINE.twice(amount)
  measure doubled = sum(double) }
table mart.daily = doubled by day
""".replace("ENGINE", engine)
story("a function of one's own", [MINE + """
example 'two times' { given raw.sales  id 1, day 2026-02-01, amount 4  then mart.daily  day 2026-02-01, doubled 8 }""", MINE.replace("x * 2", "x * 3"), MINE.replace("twice(amount)", "twice(amount * 1)")],
      ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None), ("still", None), ("says", "test", "1 examples hold"),
      ("alike", "select day, doubled from mart.daily order by day", f"select day, 2 * sum(amount) from {NEWEST} as s group by day order by day"),
      ("says", "same", "not tried"), ("program", 1), ("refresh", None), ("alike", "select day, doubled from mart.daily order by day", f"select day, 3 * sum(amount) from {NEWEST} as s group by day order by day"))

# ---------------------------------------------------------------- what SQL reads
story("a promise about what follows what is not true", [KEYED + """
each place is one shop from ENGINE\"\"\"select shop, sum(amount) as total from raw.sales group by shop\"\"\" { shop int  total decimal [EUR]  follows raw.sales by id as shop } { measure places = count() }
table mart.t = shop, total of each place
""".replace("ENGINE", engine)], ("load", SALES_T + rows("sales", *[(i, i % 3, "2026-02-01", 1, A) for i in range(12)])), ("refresh", None),
      ("load", rows("sales", (40, 2, "2026-02-01", 5, B))), ("lies", None), ("differs", "mart.t"))
for name, like in (("id", "the key"), ("stamp", "the time of arrival")):
    story(f"what a text follows is called like {like} of its source", KEYED + f"""each sale is one id in raw.sales latest by stamp
each place is one {name} from {engine}\"\"\"select s.shop as {name}, sum(s.amount) as total from {NEWEST} as s group by s.shop\"\"\" {{ {name} int  total decimal [EUR]  follows raw.sales by shop as {name} }} {{ measure places = count() }}
table mart.t = {name}, total of each place""", ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None),
          ("alike", f"select {name}, total from mart.t order by 1", f"select shop, sum(amount) from {NEWEST} as s group by shop order by 1"))
story("SQL that reads nothing", SALES + """
each number is one n from ENGINE\"\"\"select 1 as n union all select 2 as n\"\"\" { n int } { measure numbers = count() }
table mart.t = n of each number""".replace("ENGINE", engine), ("load", FIRST), ("refresh", None), ("see", "select n from mart.t order by n", [[1], [2]]), ("still", None))
story("SQL over a table that nobody described", SALES + """
each place is one shop from sql \"\"\"select shop, max(town) as town from raw.towns group by shop\"\"\" { shop int  town text } { measure places = count() }
table mart.t = shop, town of each place""", ("load", FIRST + table("towns", shop="int", town="text") + rows("towns", (1, "x"))), ("refresh", None), ("see", "select shop, town from mart.t order by shop", [[1, "x"]]),
      ("load", rows("towns", (1, "y"), (2, "a"))), ("refresh", "place_0"), ("see", "select shop, town from mart.t order by shop", [[1, "y"], [2, "a"]]))
story("a source that merges, in SQL", KEYED + """
each place is one shop from click\"\"\"select shop, sum(amount) as total from raw.sales final group by shop\"\"\" { shop int  total decimal [EUR]  follows raw.sales by shop as shop } { measure places = count() }
table mart.t = shop, total of each place""",
      ("load", table("sales", "(shop, id)", "ReplacingMergeTree(stamp)", id="int", shop="int", day="date", amount="dec", stamp="time") + rows("sales", *[(i, i % 3, "2026-02-01", i, A) for i in range(12)])), ("refresh", None),
      ("load", rows("sales", (3, 0, "2026-02-04", 900.5, B), (77, 1, "2026-02-01", 0.75, B))), ("refresh", "place_0"), ("still", None),
      ("alike", "select shop, total from mart.t order by shop", "select shop, sum(amount) from raw.sales final group by shop order by shop"), on=C)
story("old versions in SQL", KEYED + """
each place is one shop from click\"\"\"select shop, sum(amount) as total from raw.sales group by shop\"\"\" { shop int  total decimal [EUR] } { measure places = count() }
table mart.t = shop, total of each place""", ("load", table("sales", "(shop, id)", "ReplacingMergeTree(stamp)", id="int", shop="int", day="date", amount="dec", stamp="time") + rows("sales", (1, 1, "2026-02-01", 5, A))), ("refresh", "note: `place` reads raw.sales without FINAL"), on=C)
story("numbers of the engine in groups of groups", SALES + """
each sale is one id in raw.sales latest by stamp { time day
  measure p50 = click.quantileExact(0.5)(amount) [EUR]
  measure revenue = sum(amount) }
table mart.t = p50, p50 per month as monthly, rank(p50) per month as place, previous(p50) as before by day, shop
table mart.rows = id, amount - click.greatest(shop, 1) * 0 [EUR] as same_amount of each sale""".replace("table mart.rows = id, amount - click.greatest(shop, 1) * 0 [EUR] as same_amount of each sale", ""),
      ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None), ("still", None),
      ("alike", "select day, shop, p50, monthly, place from mart.t order by day, shop", f"select day, shop, p, m, rank() over (order by p desc) from (select day, shop, quantileExact(0.5)(amount) as p from {NEWEST} group by day, shop) as d cross join (select quantileExact(0.5)(amount) as m from {NEWEST}) as a order by day, shop"), on=C)

# ---------------------------------------------------------------- how rows lie on the disk
PLACED = SALES + """
each sale is one id in raw.sales latest by stamp { time day
  measure revenue = sum(amount)
  measure sales = count()
  stored click\"\"\"PARTITION BY toYYYYMM(day) ORDER BY (day, id) SETTINGS index_granularity = 1024;
    ADD INDEX by_shop shop TYPE set(100) GRANULARITY 1\"\"\" }
table mart.daily = revenue, sales by day, shop
  stored click\"\"\"PARTITION BY toYear(day) ORDER BY (shop, day) TTL day + INTERVAL 5 YEAR SETTINGS deduplicate_merge_projection_mode = 'rebuild';
    MODIFY COLUMN sales UInt32 CODEC(Delta, ZSTD(3)); ADD PROJECTION by_shop (SELECT shop, sum(revenue) GROUP BY shop)\"\"\"
table mart.rows = id, shop, day, amount of each sale"""
LAID = "select match(create_table_query, 'PARTITION BY toYYYYMM.day.+ORDER BY .day, id.+index_granularity = 1024'), match(create_table_query, 'INDEX by_shop shop TYPE set') from system.tables where name = 'sale_0'"
story("partitions, sorting, indexes, projections, codecs, time to live", [PLACED, PLACED.replace("toYYYYMM(day)", "toYear(day)"), PLACED.replace("ADD INDEX by_shop shop TYPE set(100) GRANULARITY 1", "ADD INDEX by_shop shop TYPE nothing_like_this")],
      ("load", FIRST + rows("sales", (900, 1, "2015-01-01", 7, A), (901, 1, "2026-02-01", 7, A))), ("refresh", None), ("still", None), ("see", LAID, [[1, 1]]),
      ("see", "select partition, sum(rows) from system.parts where active and table = 'sale_0' group by partition order by partition", [["201501", 1], ["202602", 41]]),
      ("see", "select match(create_table_query, 'PROJECTION by_shop'), match(create_table_query, 'sales. UInt32 CODEC.Delta.4., ZSTD.3..'), match(create_table_query, 'TTL day . toIntervalYear.5.') from system.tables where name = 'out_mart_daily'", [[1, 1, 1]]),
      # to another month, and to a day so long ago that its new row is thrown away: the old one must not come back
      ("load", rows("sales", (3, 0, "2026-03-04", 900.5, B), (901, 1, "2015-02-01", 8, B)) + "delete from raw.sales where id = 5;"), ("refresh", None), ("refresh", None, "--whole"), ("still", None),
      ("load", rows("sales", (4, 0, "2026-03-04", 900.5, "2026-03-03 10:00:00"), (6, 1, "2015-02-01", 8, "2026-03-03 10:00:00"))), ("refresh", None),
      ("see", "optimize table _kept.sale_0 final; optimize table _kept.out_mart_daily final; select count(), uniqExact(id) from mart.rows", [[41, 41]]), ("see", "select count() from mart.daily where toYear(day) = 2015", [[0]]), ("still", None),
      ("load", rows("sales", (6, 1, "2026-02-01", 8, "2026-03-04 10:00:00"))), ("refresh", None),
      ("alike", "select day, shop, revenue from mart.daily order by day, shop", f"select day, shop, sum(amount) from {NEWEST} where day > '2020-01-01' group by day, shop order by day, shop"),
      ("program", 1), ("refresh", "sale_0"), ("still", None), ("see", "select partition, count() > 0 from system.parts where active and table = 'sale_0' group by partition order by partition", [["2015", True], ["2026", True]]),
      ("program", 2), ("stops", "cannot be stored like this"), ("program", 1), ("still", None), on=C)
for what, old, new, words in [
    ("a sorting key without the key", "ORDER BY (day, id)", "ORDER BY day", "`id` is missing in ORDER BY"),
    ("rows that vanish under other numbers", "SETTINGS index_granularity = 1024", "TTL day + INTERVAL 1 YEAR", "rows of `sale` that are gone would be missing"),
    ("an engine without versions", "PARTITION BY toYYYYMM(day)", "ENGINE = MergeTree PARTITION BY toYYYYMM(day)", "does not know which version"),
    ("a table that is dropped", "ADD INDEX by_shop shop TYPE set(100) GRANULARITY 1", "DROP COLUMN shop", "is nothing that a new table needs"),
    ("rows of a thing at a table", "of each sale", "of each sale stored click\"\"\"ORDER BY id\"\"\"", "are kept once"),
    ("words that begin nothing", "PARTITION BY toYYYYMM(day)", "SPLIT BY toYYYYMM(day)", "must begin with one of"),
]:
    assert old in PLACED
    story("refused: " + what, PLACED.replace(old, new), ("refused", "stored"), ("says", "check", words), on=C)
story("rows on another disk are still there", PLACED.replace("SETTINGS index_granularity = 1024", "TTL day + INTERVAL 1 YEAR TO VOLUME 'default' SETTINGS index_granularity = 1024"), ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None), ("still", None), on=C)
story("what is stored in the way of ClickHouse runs on DuckDB", PLACED, ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None), ("still", None), on=D)

# ---------------------------------------------------------------- what only the engine knows
OBJECTS = """
source raw.sales { id int  shop int  currency text  day date  amount decimal [currency]  stamp time  arrives by stamp }
source raw.fx { currency text  rate float [EUR/currency]  stamp time  arrives by stamp }
object house.rates = click\"\"\"CREATE OR REPLACE DICTIONARY house.rates (currency String, rate Float64) PRIMARY KEY currency
  SOURCE(CLICKHOUSE(QUERY 'select currency, argMax(rate, stamp) as rate from raw.fx group by currency')) LAYOUT(COMPLEX_KEY_HASHED()) LIFETIME(0)\"\"\"
  then click\"\"\"SYSTEM RELOAD DICTIONARY house.rates\"\"\"
each sale is one id in raw.sales latest by stamp { time day
  rate float = click.dictGet('house.rates', 'rate', currency) [EUR/currency]
  measure revenue = sum(amount * rate)
  measure sales = count()
  measure top_rate float = click\"\"\"max(dictGet('house.rates', 'rate', {currency}))\"\"\" [EUR/currency] }
each daily is one day from click\"\"\"select day, sum(toFloat64(amount) * dictGet('house.rates', 'rate', currency)) as eur from {sale} group by day\"\"\" { day date  eur float [EUR] } { time day  measure eur2 = sum(eur) }
table mart.daily = revenue by day
table mart.count = sales by day
table mart.daily2 = eur2 by day
table mart.rates = top_rate by day, currency
object house.best = click\"\"\"CREATE OR REPLACE VIEW house.best AS SELECT max(revenue) AS best FROM mart.daily\"\"\"
  then click\"\"\"create table if not exists house.log(at DateTime64(3), best Float64) engine = MergeTree order by at; insert into house.log select now64(3), best from house.best\"\"\"
"""
SOLD = "create database house;" + table("sales", id="int", shop="int", currency="text", day="date", amount="dec", stamp="time") + table("fx", currency="text", rate="=Float64", stamp="time") + rows("sales", *[(i, i % 3, ("EUR", "USD")[i % 2], f"2026-02-0{1 + i % 4}", i, A) for i in range(20)]) + rows("fx", ("EUR", 1, A), ("USD", 0.5, A))
IN_EUR = lambda usd: f"select day, sum(toFloat64(amount) * if(currency = 'EUR', 1, {usd})) from raw.sales group by day order by day"
DAILY = "select day, revenue from mart.daily order by day"
story("a dictionary, and a view on what was made", [OBJECTS, OBJECTS.replace("rate Float64) PRIMARY", "rate Float32) PRIMARY"), OBJECTS.replace("COMPLEX_KEY_HASHED", "NOTHING_LIKE_THIS")],
      ("load", SOLD), ("refresh", "house.best                   made"), ("alike", DAILY, IN_EUR(0.5)), ("still", None),
      ("load", rows("fx", ("USD", 0.52, B))), ("refresh", "house.rates                  brought up to date"), ("alike", DAILY, IN_EUR(0.52)), ("alike", "select day, eur2 from mart.daily2 order by day", IN_EUR(0.52)), ("still", None),
      ("see", "select distinct currency, top_rate from mart.rates order by currency", [["EUR", 1], ["USD", 0.52]]), ("see", "select count() from house.log", [[1]]), ("alike", "select best from house.log", "select max(revenue) from mart.daily"),
      ("load", rows("sales", (77, 1, "USD", "2026-02-01", 1000, B))), ("refresh", "house.best"), ("see", "select count() from house.log", [[2]]), ("alike", DAILY, IN_EUR(0.52)),
      ("says", "same", "not tried"), ("program", 1), ("refresh", "house.rates                  made"), ("still", None), ("program", 2), ("stops", "the object `house.rates` was not made"), ("program", 1), ("still", None), on=C)
story("a materialized view of ClickHouse that goes on by itself", SALES + """
object house.stream = click\"\"\"CREATE MATERIALIZED VIEW IF NOT EXISTS house.stream ENGINE = SummingMergeTree ORDER BY shop AS SELECT shop, count() AS n FROM raw.sales GROUP BY shop\"\"\"
each sale is one id in raw.sales latest by stamp { time day  measure sales = count() }
table mart.daily = sales by day""", ("load", "create database house;" + FIRST), ("refresh", "house.stream                 made"), ("load", LATE), ("see", "select sum(n) from house.stream", [[2]]), ("refresh", None), ("still", None), on=C)
story("refused: a value that asks an object that is made later", OBJECTS.replace("amount * rate", "amount * rate * click.dictGet('house.best', 'x', 1)"), ("refused", "order"), on=C)
story("refused: an object that follows nothing that is there", OBJECTS.replace("LIFETIME(0)\"\"\"", "LIFETIME(0)\"\"\" follows raw.fxx"), ("says", "check", "there is no source, table or object `raw.fxx`", "did you mean `raw.fx`"), on=C)
story("an object of which nobody said what changes it", OBJECTS.replace("select currency, argMax(rate, stamp) as rate from raw.fx group by currency", "select ''USD'' as currency, 0.5 as rate union all select ''EUR'', 1"), ("load", SOLD), ("refresh", None), ("refresh", "sale_0"), ("alike", DAILY, IN_EUR(0.5)), on=C)
story("a macro of DuckDB", """object raw.twice = duck\"\"\"CREATE OR REPLACE MACRO raw.twice(x) AS 2 * x\"\"\" follows nothing\n""" + SALES + """
each sale is one id in raw.sales latest by stamp { time day  measure doubled = sum(duck\"\"\"raw.twice({amount})\"\"\" [EUR]) }
table mart.daily = doubled by day""", ("load", FIRST), ("refresh", "raw.twice                    made"), ("still", None), ("load", LATE), ("refresh", None), ("alike", "select day, doubled from mart.daily order by day", f"select day, 2 * sum(amount) from {NEWEST} as s group by day order by day"), on=D)

story("refused: a row of totals that nobody would see", SALES + """
each total is one day from click\"\"\"select day, sum(amount) as total from raw.sales group by day with /* all */ totals\"\"\" { day date  total decimal [EUR] } { time day  measure t = sum(total) }
table mart.daily = t by day""", ("refused", "missing"), on=C)
story("a step of a text that is called totals", SALES + """
each total is one day from click\"\"\"with totals as (select day, sum(amount) as total from raw.sales group by day) select day, total from totals\"\"\" { day date  total decimal [EUR] } { time day  measure t = sum(total) }
table mart.daily = t by day""", ("load", FIRST), ("refresh", None), ("alike", "select day, t from mart.daily order by day", "select day, sum(amount) from raw.sales group by day order by day"), on=C)
story("the engine's name inside of parameters", SALES + """
each sale is one id in raw.sales latest by stamp { time day
  measure some click.Map(Int64, Decimal(38, 2)) [EUR] = click.sumMapFiltered(click.array(1, 2))(click.array(shop), click.array(amount)) }
table mart.daily = some by day""", ("load", FIRST), ("refresh", None), ("load", LATE), ("refresh", None),
      ("alike", "select day, toString(some) from mart.daily order by day", f"select day, toString(sumMapFiltered([1, 2])([shop], [amount])) from {NEWEST} group by day order by day"), on=C)
story("the time of the engine inside of its aggregate", SALES + """
each sale is one id in raw.sales latest by stamp { time day  measure past int = click\"\"\"countIf({stamp} < now())\"\"\" }
table mart.daily = past by day""", ("load", FIRST), ("refresh", None), ("refresh", "mart_daily"), on=C)

main()
