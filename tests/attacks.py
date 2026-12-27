"""Cases that broke other designs, tried on this one: the right numbers after every load, or the refusal.

attacks.py <duck|click> [name ...]
"""
import csv, io, os, re, shutil, subprocess, sys, tempfile
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANG = os.environ.get("HERESY", HERE + "/target/release/sin")
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
engine, wanted = sys.argv[1], sys.argv[2:]
TYPES = {"duck": dict(int="BIGINT", text="VARCHAR", decimal="DECIMAL(18, 2)", rate="DECIMAL(18, 6)", date="DATE", time="TIMESTAMP"),
         "click": dict(int="Int64", text="String", decimal="Decimal(18, 2)", rate="Decimal(18, 6)", date="Date", time="DateTime64(6, 'UTC')")}[engine]


def run_sql(db, text):
    cmd = [DUCK, "-no-agent", "-bail", "-csv", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--path", db, "--output-format", "CSVWithNames"]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr: raise AssertionError("sql: " + r.stderr[:600])
    return list(csv.reader(io.StringIO(r.stdout)))[1:]


def tables(program):
    """The raw tables that the program describes."""
    out = "CREATE SCHEMA raw;" if engine == "duck" else "CREATE DATABASE raw;"
    for name, body in re.findall(r"source (\S+) \{(.*?)\}", program, re.S):
        cols = []
        for c in re.findall(r"(\w+) (int|text|state|kind|decimal|date|time)\b([^\n]*?)(?=  \w+ |\n|$)", re.sub(r"(arrives by|key) .*", "", body)):
            t = TYPES["rate" if "/" in c[2] else "text" if c[1] in ("state", "kind") else c[1]]
            cols.append(f"{c[0]} " + (f"Nullable({t})" if engine == "click" and "null" in c[2] else t))
        out += f"CREATE TABLE {name}({', '.join(cols)})" + (" ENGINE = MergeTree ORDER BY tuple()" if engine == "click" else "") + ";\n"
    return out


def lang(cmd, db, files, *more):
    flags = ["--click"] if engine == "click" else []
    return subprocess.run([LANG, cmd, "--unsaid", *flags, *([f"--db={db}"] if db else []), *more, *files], capture_output=True, text=True)


SHOP = """days in 'UTC'
source raw.orders {
  order_id int  customer_id int  day date  status state in ('paid', 'cancelled')  currency text
  amount decimal [currency]  updated_at time  loaded_at time
  arrives by loaded_at
}
source raw.lines { order_id int  line_no int  category text  value decimal [order.currency]  cost decimal [EUR]  loaded_at time  arrives by loaded_at }
source raw.customers { customer_id int  country text or null means none  loaded_at time  arrives by loaded_at }
source raw.rates { currency text  day date  eur decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
each rate is one currency, day in raw.rates latest by loaded_at
each customer is one customer_id in raw.customers latest by loaded_at
"""
ORDER = "each order is one order_id in raw.orders latest by updated_at {\n  -> customer or missing\n  -> rate or wait\n  time day\n  counts when status in ('paid', 'cancelled')\n  money = amount * rate.eur\n"
T = lambda n: f"'2027-01-01 00:0{n}:00'"
CASES = {}


def case(f): CASES[f.__name__] = f; return f


def order(i, day, amount, load, customer=1, status="paid", currency="EUR", at=None): return f"INSERT INTO raw.orders VALUES ({i}, {customer}, '{day}', '{status}', '{currency}', {amount}, {T(at or load)}, {T(load)});"
def line(o, n, cat, value, cost, load): return f"INSERT INTO raw.lines VALUES ({o}, {n}, '{cat}', {value}, {cost}, {T(load)});"
def rate(cur, day, eur, load): return f"INSERT INTO raw.rates VALUES ('{cur}', '{day}', {eur}, {T(load)});"
def customer(i, country, load): return f"INSERT INTO raw.customers VALUES ({i}, {country}, {T(load)});"


@case
def a_rate_between_two_others():
    "the rate as of a day changes when a rate of an earlier day arrives"
    p = SHOP + ORDER.replace("-> rate or wait", "-> rate as of day however old or wait") + "  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, order(1, "2026-12-03", 100, 1, currency="USD") + rate("USD", "2026-12-01", 0.90, 1), {"mart.r": [["2026-12-03", 90, 0]]}
    yield p, rate("USD", "2026-12-02", 0.95, 2), {"mart.r": [["2026-12-03", 95, 0]]}
    yield p, rate("USD", "2026-12-04", 0.99, 3) + rate("GBP", "2026-12-03", 1.2, 3), {"mart.r": [["2026-12-03", 95, 0]]}


@case
def a_row_behind_the_watermark():
    "a version that becomes visible after a newer one"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, order(1, "2026-12-03", 100, 1, currency="USD") + rate("USD", "2026-12-03", 0.90, 1) + rate("EUR", "2026-12-03", 1, 3), {"mart.r": [["2026-12-03", 90, 0]]}
    yield p, rate("USD", "2026-12-03", 0.95, 2), {"mart.r": [["2026-12-03", 95, 0]]}


@case
def groups_that_share_an_order():
    "category numbers cannot be added up to a total; the total is counted from rows"
    p = SHOP + ORDER + "}\neach line is one order_id, line_no in raw.lines, part of order {\n  measure sold_orders = count(distinct order_id)\n}\ntable mart.c = sold_orders, sold_orders per all as of_all by category\n"
    yield p, order(1, "2026-12-03", 100, 1) + line(1, 1, "A", 50, 0, 1) + line(1, 2, "B", 50, 0, 1), {"mart.c": [["A", 1, 1], ["B", 1, 1]]}
    yield p, order(2, "2026-12-03", 100, 2) + line(2, 1, "B", 50, 0, 2), {"mart.c": [["A", 1, 2], ["B", 2, 2]]}


@case
def one_population_for_margin():
    "a rule about what counts holds for revenue and cost alike"
    p = SHOP + ORDER + "  counts when status in ('paid') not ('cancelled')\n  measure revenue = sum(money)\n}\neach line is one order_id, line_no in raw.lines, part of order {\n  measure cost = sum(cost) where order.money is not null\n}\nmeasure margin = (revenue - cost) / revenue\ntable mart.m = margin, waiting(revenue) as waiting by day\n"
    yield p, rate("EUR", "2026-01-01", 1, 1) + order(1, "2026-01-01", 100, 1) + order(2, "2026-01-01", 100, 1, status="cancelled") + line(1, 1, "A", 100, 99, 1), {"mart.m": [["2026-01-01", 0.01, 0]]}


@case
def closing_stock():
    "the last count of every product, also when it was counted on another day or is not known"
    p = "days in 'UTC'\nsource raw.stock { category text  product_id int  day date  pieces int [piece] or null means none at day  loaded_at time  arrives by loaded_at }\neach count is one product_id, day in raw.stock latest by loaded_at {\n  time day\n  measure stock = sum(pieces) at last day per product_id\n}\ntable mart.s = stock by month, category\n"
    i = lambda *v: "INSERT INTO raw.stock VALUES " + ", ".join(f"('{c}', {pr}, '2026-12-{d}', {q}, {T(l)})" for c, pr, d, q, l in v) + ";"
    yield p, i(("A", 1, 30, 9, 1), ("A", 1, 31, 5, 1), ("A", 2, 30, 7, 1), ("B", 3, 30, 7, 1), ("B", 3, 31, "NULL", 1)), {"mart.s": [["2026-12-01", "A", 12], ["2026-12-01", "B", ""]]}
    yield p, i(("A", 2, 31, 1, 2)), {"mart.s": [["2026-12-01", "A", 6], ["2026-12-01", "B", ""]]}


@case
def cents_in_a_few_rows():
    "a change of scale in one order of three passes every median, but not a rule about the order's own lines"
    p = SHOP + ORDER + "  require amount <= 2 * sum(line.value) 'an order is worth more than twice its lines'\n  measure revenue = sum(money)\n}\neach line is one order_id, line_no in raw.lines, part of order { }\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, rate("EUR", "2026-12-03", 1, 1) + order(1, "2026-12-03", 100, 1) + line(1, 1, "A", 100, 0, 1), {"mart.r": [["2026-12-03", 100, 0]]}
    yield p, order(2, "2026-12-03", 100, 2) + line(2, 1, "A", 1, 0, 2) + order(3, "2026-12-03", 100, 2) + line(3, 1, "A", 100, 0, 2), "an order is worth more than twice its lines"


@case
def an_order_changes_hands():
    "the old owner loses an order although nothing about the owner arrived"
    p = SHOP.replace("each customer is one customer_id in raw.customers latest by loaded_at\n", "each customer is one customer_id in raw.customers latest by loaded_at {\n  first_day = min(order.day)\n  measure customers = count()\n}\n") + ORDER + "}\ntable mart.a = customers by first_day\n"
    yield p, customer(1, "'ES'", 1) + customer(2, "'ES'", 1) + order(7, "2026-12-01", 1, 1, customer=1) + order(8, "2026-12-02", 1, 1, customer=1) + order(9, "2026-12-03", 1, 1, customer=2), {"mart.a": [["2026-12-01", 1], ["2026-12-03", 1]]}
    yield p, order(7, "2026-12-01", 1, 2, customer=2), {"mart.a": [["2026-12-01", 1], ["2026-12-02", 1]]}


@case
def a_definition_goes_back():
    "undo after new rows came: the old table must not come back as it was"
    a = SHOP + ORDER + "  measure revenue = sum(amount)\n}\ntable mart.r = revenue by currency\n"
    b = a.replace("  measure revenue", "  counts when status in ('paid') not ('cancelled')\n  measure revenue")
    yield a, order(1, "2026-12-03", 10, 1), {"mart.r": [["EUR", 10]]}
    yield b, order(2, "2026-12-03", 20, 2, status="cancelled"), {"mart.r": [["EUR", 10]]}
    yield a, "", {"mart.r": [["EUR", 30]]}


@case
def money_by_category():
    "an amount of the order is shared among its lines by their value; a late line changes the shares of the others"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n}\neach line is one order_id, line_no in raw.lines, part of order {\n  part = order.money split by value\n  measure category_revenue = sum(part)\n}\ntable mart.c = category_revenue, waiting(category_revenue) as waiting by category\n"
    yield p, rate("EUR", "2026-12-03", 1, 1) + order(1, "2026-12-03", 100, 1) + line(1, 1, "Books", 30, 0, 1) + line(1, 2, "Games", 30, 0, 1), {"mart.c": [["Books", 50, 0], ["Games", 50, 0]]}
    yield p, line(1, 3, "Games", 40, 0, 2), {"mart.c": [["Books", 30, 0], ["Games", 70, 0]]}
    yield p, order(2, "2026-12-03", 100, 3) + line(2, 1, "Books", 8, 0, 3), {"mart.c": [["Books", 130, 0], ["Games", 70, 0]]}


@case
def no_country_is_not_an_empty_one():
    "a customer without a country, with an empty one, and no customer at all: the source says which of them mean the same"
    p = SHOP + ORDER + "  country = customer.country else '(none)'\n  measure orders = count()\n}\ntable mart.r = orders by country\n"
    yield p, customer(11, "''", 1) + customer(13, "NULL", 1) + order(2, "2026-12-03", 1, 1, customer=11) + order(3, "2026-12-03", 1, 1, customer=12) + order(4, "2026-12-03", 1, 1, customer=13), "an empty text in a column that says only `or null`"
    both = p.replace("country text or null means none", "country text or null or '' means none")
    yield both, "", {"mart.r": [["(none)", 3]]}
    yield both, customer(12, "'IT'", 2), {"mart.r": [["(none)", 2], ["IT", 1]]}


@case
def the_day_in_prague():
    "half past eleven at night in UTC is already the next year in Prague"
    p = "days in 'Europe/Prague'\nsource raw.clicks { click_id int  clicked_at time  loaded_at time  arrives by loaded_at }\neach click is one click_id in raw.clicks {\n  time day\n  day = day(clicked_at)\n  measure clicks = count()\n}\ntable mart.d = clicks by day\ntable mart.y = clicks by year\n"
    yield p, f"INSERT INTO raw.clicks VALUES (1, '2026-12-31 23:30:00', {T(1)}), (2, '2026-12-31 22:30:00', {T(1)}), (3, '2026-06-30 22:30:00', {T(1)});", {"mart.d": [["2026-07-01", 1], ["2026-12-31", 1], ["2027-01-01", 1]], "mart.y": [["2026-01-01", 2], ["2027-01-01", 1]]}


@case
def which_clock_decides():
    "cancelled in December, placed in November: the author names the clock"
    a = SHOP + ORDER + "  since 2026-12-01 counts when status in ('paid') not ('cancelled')\n  measure orders = count()\n}\ntable mart.r = orders by month\n"
    b = a.replace("since 2026-12-01 counts", "since 2026-12-01 by updated_at counts")
    rows = "".join(f"INSERT INTO raw.orders VALUES ({i}, 1, '{d}', 'cancelled', 'EUR', 1, '{u} 10:00:00', {T(1)});" for i, d, u in [(1, "2026-11-20", "2026-11-21"), (2, "2026-11-20", "2026-12-03"), (3, "2026-12-02", "2026-12-03")])
    yield a, rows, {"mart.r": [["2026-11-01", 2]]}
    yield b, "", {"mart.r": [["2026-11-01", 1]]}


@case
def the_old_version_is_gone():
    "the engine merged the old version of a customer away: nothing says any more where the money was"
    p = SHOP + ORDER + "  country = customer.country else '(none)'\n  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by country\n"
    yield p, rate("EUR", "2026-12-03", 1, 1) + customer(1, "'ES'", 1) + order(1, "2026-12-03", 100, 1), {"mart.r": [["ES", 100, 0]]}
    drop = "DELETE FROM raw.customers WHERE country = 'ES';" if engine == "duck" else "ALTER TABLE raw.customers DELETE WHERE country = 'ES' SETTINGS mutations_sync = 1;"
    yield p, drop + customer(1, "'IT'", 2), {"mart.r": [["IT", 100, 0]]}


@case
def half_a_margin():
    "revenue waits for a rate, cost does not: the margin of both is refused, and there are two ways out"
    p = SHOP + ORDER + "  cost = sum(line.cost)\n  measure revenue = sum(money)\n  measure cost = sum(cost)\n  measure known_cost = sum(cost) where money is not null\n}\neach line is one order_id, line_no in raw.lines, part of order { }\n"
    yield p + "table mart.m = (revenue - cost) / revenue as margin, waiting(revenue) as waiting by day\n", None, "[same-rows]"
    q = p + "table mart.m = (revenue - known_cost) / revenue as margin, complete((revenue - cost) / revenue) as full_margin, waiting(revenue) as waiting by day\n"
    yield q, rate("EUR", "2026-12-03", 1, 1) + order(1, "2026-12-03", 100, 1) + line(1, 1, "A", 1, 80, 1) + order(2, "2026-12-03", 100, 1, currency="GBP") + line(2, 1, "A", 1, 90, 1), {"mart.m": [["2026-12-03", 0.2, "", 1]]}
    yield q, rate("GBP", "2026-12-03", 1.1, 2), {"mart.m": [["2026-12-03", 40 / 210, 40 / 210, 0]]}


@case
def nobody_said_that_it_waits():
    "a number that is not complete is not published as if it were"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n  measure orders = count()\n}\n"
    yield p + "table mart.r = revenue by day\n", None, "[gap]"
    yield p + "table mart.r = orders by day when revenue > 10\n", None, "[gap]"
    yield p + "measure average = revenue / orders\n", None, "[same-rows]"


@case
def an_amount_counted_per_line():
    "dividing by one does not make an amount of the order an amount of the line"
    p = SHOP + ORDER + "}\neach line is one order_id, line_no in raw.lines, part of order {\n  measure m = sum(order.amount / 1.0)\n}\ntable mart.r = m by order.currency\n"
    yield p, None, "[repeated]"
    yield p.replace("order.amount / 1.0", "order.amount + value * 0"), None, "[repeated]"


@case
def cancelled_and_then_a_rate():
    "a row that left the numbers comes up again when its rate changes"
    p = SHOP + ORDER + "  counts when status in ('paid') not ('cancelled')\n  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, rate("EUR", "2027-01-05", 1, 1) + rate("USD", "2027-01-05", 0.9, 1) + order(1, "2027-01-05", 100, 1, currency="USD") + order(2, "2027-01-05", 200, 1), {"mart.r": [["2027-01-05", 290, 0]]}
    yield p, order(1, "2027-01-05", 100, 2, currency="USD", status="cancelled"), {"mart.r": [["2027-01-05", 200, 0]]}
    yield p, rate("USD", "2027-01-05", 0.95, 3), {"mart.r": [["2027-01-05", 200, 0]]}


@case
def new_is_not_new_any_more():
    "a late order of November makes a customer of December an old one"
    p = SHOP + ORDER + "  is_first = month(day) = min(month(day)) per customer_id\n  measure new_customers = count(distinct customer_id) where is_first\n}\ntable mart.n = new_customers by month\n"
    yield p, order(1, "2026-12-03", 1, 1, customer=5) + order(2, "2026-12-04", 1, 1, customer=6), {"mart.n": [["2026-12-01", 2]]}
    yield p, order(3, "2026-11-30", 1, 2, customer=5), {"mart.n": [["2026-11-01", 1], ["2026-12-01", 1]]}


@case
def a_second_dated_rule():
    "a later rule must not bring back what an earlier one took out, unless the earlier one has an end"
    p = SHOP + ORDER + "  since 2026-01-01 counts when status in ('paid') not ('cancelled')\n  since 2026-03-01 counts when amount < 50\n  measure revenue = sum(amount)\n}\ntable mart.r = revenue by day, currency\n"
    q = p.replace("since 2026-01-01 counts", "since 2026-01-01 until 2026-03-05 counts")
    yield p, order(1, "2026-03-04", 25, 1, status="cancelled") + order(2, "2026-03-04", 60, 1) + order(3, "2026-03-04", 40, 1) + order(4, "2026-03-05", 25, 1, status="cancelled") + order(5, "2025-12-31", 25, 1, status="cancelled"), {"mart.r": [["2025-12-31", "EUR", 25], ["2026-03-04", "EUR", 40]]}
    yield q, "", {"mart.r": [["2025-12-31", "EUR", 25], ["2026-03-04", "EUR", 40], ["2026-03-05", "EUR", 25]]}


@case
def one_rate_twice():
    "a row that is delivered twice stops nothing; two rates for one day do"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, order(1, "2026-12-03", 100, 1, currency="USD") + rate("USD", "2026-12-03", 0.90, 1) * 2, {"mart.r": [["2026-12-03", 90, 0]]}
    yield p, rate("USD", "2026-12-03", 0.95, 2) + rate("USD", "2026-12-03", 0.96, 2), "two different rows of raw.rates"


@case
def averages_beside_a_gap():
    "a missing rate is no zero, in no engine"
    p = SHOP + ORDER + "  measure average = avg(money)\n  measure smallest = min(money)\n  measure priced = count() where money is not null\n}\ntable mart.r = average, smallest, priced, waiting(average) as waiting by day\n"
    yield p, order(1, "2026-12-03", 10, 1, currency="USD") + order(2, "2026-12-03", 20, 1, currency="USD") + order(3, "2026-12-03", 30, 1, currency="GBP") + rate("USD", "2026-12-03", 1, 1), {"mart.r": [["2026-12-03", 15, 10, 2, 1]]}


@case
def an_order_without_lines():
    "its money is in no category, and somebody says so; weights that add up to nothing are shared evenly"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n}\neach line is one order_id, line_no in raw.lines, part of order {\n  part = order.money split by value\n  measure category_revenue = sum(part)\n}\ntable mart.c = category_revenue, waiting(category_revenue) as waiting by category\n"
    yield p, rate("EUR", "2026-12-03", 1, 1) + order(1, "2026-12-03", 100, 1) + order(2, "2026-12-03", 50, 1) + line(1, 1, "Books", 0, 0, 1) + line(1, 2, "Games", 0, 0, 1), {"mart.c": [["Books", 50, 0], ["Games", 50, 0]], "said": "order without any line: their `order.money` is in no `line.part`"}


@case
def unknown_is_also_a_word():
    "somebody writes the word that stands for a missing country"
    p = SHOP + ORDER + "  country = customer.country else 'unknown'\n  measure orders = count()\n}\ntable mart.r = orders by country\n"
    yield p, customer(11, "'unknown'", 1) + order(2, "2026-12-03", 1, 1, customer=11) + order(3, "2026-12-03", 1, 1, customer=12), {"mart.r": [["unknown", 2]], "said": "raw.customers.country holds 'unknown' itself"}


@case
def not_as_described():
    "a source with other types or without a column"
    p = SHOP + ORDER + "  measure revenue = sum(money)\n}\ntable mart.r = revenue, waiting(revenue) as waiting by day\n"
    yield p, order(1, "2026-12-03", 10, 1) + rate("EUR", "2026-12-03", 1, 1), {"mart.r": [["2026-12-03", 10, 0]]}
    yield p, "ALTER TABLE raw.rates RENAME COLUMN eur TO euros;", "raw.rates has no column `eur`"


def same(got, want):
    if len(got) != len(want): return False
    for g, w in zip(sorted(got), sorted([[str(x) for x in r] for r in want])):
        for a, b in zip(g, w):
            a = "" if a in ("NULL", "\\N") else a
            try: ok = abs(float(a) - float(b)) < 1e-6
            except ValueError: ok = a == b
            if not ok: return False
    return True


def play(name):
    d = tempfile.mkdtemp(prefix=f"attack_{engine}_"); db = d + "/db"
    try:
        for n, (program, load, want) in enumerate(CASES[name](), 1):
            f = f"{d}/p.each"; open(f, "w").write(program)
            if load is None:
                r = lang("check", None, [f])
                if want not in r.stdout + r.stderr or r.returncode == 0: return f"step {n}: expected the refusal {want}, got: {(r.stdout + r.stderr)[:500]}"
                continue
            if n == 1 or not os.path.exists(db): run_sql(db, tables(program))
            if load: run_sql(db, load)
            r = lang("refresh", db, [f])
            if isinstance(want, str):
                if r.returncode == 0 or want not in r.stdout + r.stderr: return f"step {n}: expected a stop with '{want}', got: {(r.stdout + r.stderr)[:500]}"
                continue
            if r.returncode: return f"step {n}: {(r.stdout + r.stderr)[:900]}"
            said = want.pop("said", "")
            if said not in r.stdout: return f"step {n}: expected the note '{said}', got: {r.stdout[:500]}"
            for t, rows in want.items():
                got = run_sql(db, f"SELECT * FROM {t};")
                if not same(got, rows): return f"step {n}: {t} is {sorted(got)}, expected {rows}"
            a = lang("audit", db, [f])
            if a.returncode: return f"step {n}: audit: {(a.stdout + a.stderr)[:600]}"
        return None
    except AssertionError as x: return str(x)
    finally: shutil.rmtree(d, ignore_errors=True)


names = [n for n in CASES if not wanted or n in wanted]
with ThreadPoolExecutor(6) as pool: results = list(pool.map(play, names))
for n, r in zip(names, results): print(f"{'ok  ' if r is None else 'FAIL'} {n}: {CASES[n].__doc__ or ''}" + (f"\n     {r}" if r else ""))
bad = sum(r is not None for r in results)
print(f"{engine}: {len(names) - bad} of {len(names)} attacks survived"); sys.exit(bad > 0)
