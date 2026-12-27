"""What nobody has said, asked at the first load: columns that the program does not name, values that nobody has listed, keys that do not look like
the others, a flood of rows; and the first look at a new table, which is published only after somebody has seen it.

look.py <duck|click> [word in the name]
"""
from stories import engine, main, rows, story, table

DAY = lambda i: f"2026-03-{1 + i % 28:02}"
PEOPLE = """
source raw.sales { id int  shop kind in ('north', 'south') or other  day date  amount decimal [EUR]  stamp time  arrives by stamp IGNORES }
each sale is one id in raw.sales latest by stamp { time day  COUNTS  measure sales = count()  measure revenue = sum(amount) }
table mart.t = sales, revenue by day
table mart.s = sales by shop
MORE"""
def people(ignores="", counts="", more=""): return PEOPLE.replace("IGNORES", ignores).replace("COUNTS", counts).replace("MORE", more)
MARKED = table("sales", id="int", shop="text", day="date", amount="dec", _deleted="bool", till="text", note="text", customer_id="int", stamp="time")
some = lambda ids, stamp="2026-04-01 08:00:00", shop=lambda i: ("north", "south")[i % 2], gone=False: rows("sales", *[(i, shop(i), DAY(i), 5 + i, gone, "ABC"[i % 3], f"note {i}", i % 5, stamp) for i in ids])
LOOK = "a first look, before anybody reads this"

# ---- columns that the program does not name ----
story("a column that nobody speaks of", [people(), people("ignores _deleted, till"), people("ignores _deleted because 'a deleted sale is a sale as well: the shop keeps what it has sold' ignores till")],
      ("load", MARKED + some(range(60))), ("stops", ("raw.sales has columns that the program does not name", "column _deleted", "column till", "A (20)")), ("silent", "column note", "column customer_id"),
      ("program", 1), ("refused", "why"), ("program", 2), ("stops", (LOOK, "mart.t: 28 rows, from 2026-03-01 to 2026-03-28")), ("refresh", None, "--seen"), ("still", None), asks=True)
story("a column that comes later", people("ignores _deleted, till because 'deleted ones are shown as well, and nobody asks till when'"),
      ("load", MARKED + some(range(60))), ("refresh", None, "--seen"), ("load", "alter table raw.sales add column is_void bool;" + "alter table raw.sales add column colour text;".replace("text", "text" if engine == "duck" else "String")),
      ("load", f"insert into raw.sales {'by name ' if engine == 'duck' else '(id, shop, day, amount, _deleted, till, note, customer_id, stamp, is_void, colour) '}select 100 as id, 'north' as shop, cast('2026-03-28' as date) as day, 5 as amount, false as _deleted, 'A' as till, 'n' as note, 1 as customer_id, cast('2026-04-02 08:00:00' as {'timestamp' if engine == 'duck' else 'DateTime64(3)'}) as stamp, true as is_void, 'red' as colour;"),
      ("refresh", ("note: raw.sales has a new column that looks as if it decides", "is_void")), ("silent", "colour"), asks=True)
story("a program from before that is asked nothing", people(), ("load", MARKED + some(range(60))), ("refresh", None), ("still", None))

# ---- values of an open list ----
SHOPS = people("ignores _deleted, till because 'deleted ones are shown as well, and nobody asks till when'")
story("a shop that nobody has listed", [SHOPS, SHOPS.replace("'south')", "'south', 'west')")], ("load", MARKED + some(range(60), shop=lambda i: "west" if i > 55 else "north")),
      ("stops", ("raw.sales.shop has values that nobody has listed, and the program asks for this column", "west (4)")), ("silent", LOOK), ("program", 1), ("stops", (LOOK, "mart.s: 2 rows")),
      ("refresh", ("a first look, published because of `--seen`", "mart.s: 2 rows"), "--seen"), ("load", some([70], "2026-04-02 08:00:00", shop=lambda i: "west")), ("refresh", None), ("silent", "are not listed", "first look"),
      ("load", some([71], "2026-04-03 08:00:00", shop=lambda i: "east")), ("refresh", ("are not listed", "east")), asks=True)

# ---- keys and texts ----
PARCELS = """
source raw.parcels { code text  town text  day date  stamp time  arrives by stamp }
each parcel is one code in raw.parcels latest by stamp { time day  measure parcels = count() }
table mart.t = parcels by town"""
P = table("parcels", code="text", town="text", day="date", stamp="time")
parcels = lambda ids, stamp="2026-04-01 08:00:00", code=lambda i: f"{10 ** 9 + i * 7919}", town=lambda i: "Brno": rows("parcels", *[(code(i), town(i), DAY(i), stamp) for i in ids])
story("a few parcels with another kind of number", PARCELS, ("load", P + parcels(range(300)) + parcels([1, 2], code=lambda i: f"TEST{i}")), ("refresh", ("note: raw.parcels.code: a few do not look like the others", "TEST1")),
      ("load", parcels([301], "2026-04-02 08:00:00")), ("refresh", None), ("silent", "do not look like the others"), ("load", parcels([3], "2026-04-03 08:00:00", code=lambda i: f"X-{i}")), ("refresh", ("do not look like the others", "X-3")))
story("numbers of any length", PARCELS, ("load", P + parcels(range(300), code=lambda i: str(i * i))), ("refresh", None), ("silent", "do not look like the others"))
story("a character that nobody sees", PARCELS, ("load", P + parcels(range(60))), ("refresh", None), ("silent", "nobody sees"), ("load", parcels([80], "2026-04-02 08:00:00", town=lambda i: "Brno\u200b").replace("\\u200b", "\u200b")),
      ("refresh", ("note: raw.parcels has texts with characters that nobody sees", "town")))

# ---- more rows than ever ----
days = lambda d, n: rows("parcels", *[(f"{d:02}{i:06}", "Brno", f"2026-03-{d:02}", f"2026-03-{d:02} 08:00:00") for i in range(n)])
story("a flood", PARCELS, ("load", P + "".join(days(d, 20 + d % 3) for d in range(1, 21))), ("refresh", None), ("load", days(21, 40)), ("refresh", None), ("silent", "more than three times"), ("load", days(22, 200)), ("refresh", ("note: raw.parcels: more than three times the rows", "200")))

# ---- the first look ----
SHOP = """
source raw.customers { id int  name text  city text or null means none  stamp time  arrives by stamp }
source raw.orders { id int  customer_id int  status state in ('paid', 'void')  channel kind in ('web', 'desk')  list_price decimal [EUR] or null means none  price decimal [EUR]  paid_price decimal [EUR] or null means none  reason text or null means none  currency text
                    placed date  stamp time  arrives by stamp }
each customer is one id in raw.customers latest by stamp
each order is one id in raw.orders latest by stamp where channel in ('web') not ('desk') {
  -> customer(customer_id) or missing
  time placed
  counts when status in ('paid') not ('void')
  value = paid_price else price because 'the customer has paid it' not 'what the shop asked for'
  refund = reason is not null
  measure orders = count()  measure value_sum = sum(value)  measure refunds = count() where refund  measure dear = count() where price > 1000 because 'the desk wants to know'  measure all_ = count() where price > 0
}
table mart.t = orders, value_sum, refunds, dear, all_ by day
table mart.names = orders by month, customer_id, customer.name else '?' as name
table mart.list = id, channel, list_price, currency, value of each order"""
ORDERS = (table("customers", id="int", name="text", city="text?", stamp="time") + table("orders", id="int", customer_id="int", status="text", channel="text", list_price="dec?", price="dec", paid_price="dec?", reason="text?", currency="text", placed="date", stamp="time")
          + rows("customers", *[(i, f"name {i}", None, "2026-04-01") for i in range(8)])
          + rows("orders", *[(i, i % 8, "void" if i % 10 == 9 else "paid", "desk" if i % 4 == 3 else "web", None, 20, 18 if i % 3 == 0 else None, "CANCELLED" if i % 6 == 0 else "late" if i % 6 == 1 else None, "EUR", DAY(i // 4), "2026-04-01") for i in range(120)])
          + rows("orders", (500, 1, "void", "web", None, 20, None, None, "EUR", "2026-04-09", "2026-04-01")))
story("the first look at three tables", SHOP, ("load", ORDERS),
      ("stops", (LOOK, "mart.t: 28 rows, from 2026-03-01 to 2026-03-28", "it ends with 2026-03-28, and the last order is of 2026-04-09", "list_price is empty in 84 of 84 rows", "currency is the same in all rows: EUR",
                 "`(price > 1000)` in `dear` takes none of 84 rows of order", "`(price > 0)` in `all_` takes all of 84 rows of order", "order: `where (channel in ('web') not ('desk'))` leaves out 30 of 121 rows of raw.orders",
                 "7 of 91 rows of order do not count", "order.value: in 30 of 91 rows `paid_price` and `price` are both there and differ, and the first one is taken",
                 "it is only asked whether `reason` is there; what is there: ", "CANCELLED (20)", "is that right? Then once more with `--seen`; nothing was written")),
      ("silent", "customer.city"), ("refresh", None, "--seen"), ("load", rows("orders", (600, 1, "paid", "web", None, 20, None, None, "EUR", "2026-04-09", "2026-04-02"))), ("refresh", None), asks=True)
story("only the new one of two tables is shown", [SHOP, SHOP + "\ntable mart.cities = orders by customer.city else '?' as city"], ("load", ORDERS), ("refresh", None, "--seen"), ("program", 1), ("stops", (LOOK, "mart.cities")), ("silent", "mart.t:", "mart.names:"), ("refresh", None, "--seen"), asks=True)
RUNS = """
source raw.runs { id int  site kind in ('a', 'b', 'c')  course text or null means none  day date  stamp time  arrives by stamp }
each run is one id in raw.runs latest by stamp { time day }
table mart.t = id, site, course of each run"""
story("empty for one whole kind", RUNS, ("load", table("runs", id="int", site="text", course="text?", day="date", stamp="time") + rows("runs", *[(i, "abc"[i % 3], None if i % 3 == 2 else f"c{i}", DAY(i), "2026-04-01") for i in range(90)])),
      ("stops", ("course is empty in 30 of 90 rows", "course is empty wherever site is c, and hardly ever else")), asks=True)
STATIONS = """
source raw.stations { station int  day date  city text  bad int [detector]  stamp time  arrives by stamp }
each station is one station, day in raw.stations latest by stamp { time day  measure bad = sum(bad) }
table mart.t = bad by month, station, city"""
story("a name that splits a group", STATIONS, ("load", table("stations", station="int", day="date", city="text", bad="int", stamp="time") + rows("stations", *[(s, f"2026-03-{d:02}", "Brno" if s == 3 and d > 15 else f"city {s}", 1, "2026-04-01") for s in range(60) for d in range(1, 31)])),
      ("stops", "city almost always follows from the other names, and it splits 1 of 60 groups into several rows"), asks=True)
story("a table without rows", RUNS + " where day > 2026-05-01 because 'the new term'", ("load", table("runs", id="int", site="text", course="text?", day="date", stamp="time") + rows("runs", (1, "a", "x", "2026-03-01", "2026-04-01"))), ("stops", "mart.t has no rows"), asks=True)

# ---- the side chat: a value that is compared with an amount of the row itself ----
OPEN = """
source raw.bills { id int  due date  balance decimal [USD]  stamp time  arrives by stamp }
source raw.paid { id int  bill_id int  paid_on date  stamp time  arrives by stamp }
each payment is one id in raw.paid latest by stamp { -> bill(bill_id) }
each bill is one id in raw.bills latest by stamp { time due  open = balance != 0  last_paid = max(payment.paid_on)  measure bills = count()  measure late = count() where open and last_paid is not null and due < last_paid }
table mart.t = bills, late by month"""
story("the last payment and the day it was due", OPEN, ("load", table("bills", id="int", due="date", balance="dec", stamp="time") + table("paid", id="int", bill_id="int", paid_on="date", stamp="time")
      + rows("bills", *[(i, "2026-01-10", i % 2, "2026-03-01") for i in range(1, 11)]) + rows("paid", *[(i, i, "2026-02-10", "2026-03-01") for i in range(1, 6)])), ("refresh", None), ("see", "select bills, late from mart.t", [[10, 3]]),
      ("load", rows("paid", (20, 7, "2026-02-11", "2026-03-02")) + rows("bills", (1, "2026-02-20", 1, "2026-03-02"))), ("refresh", None), ("see", "select bills, late from mart.t order by month", [[9, 3], [1, 0]]))

# ---- the first look into a text of SQL ----
TEXT = """
source raw.stays { id int  person int  sort kind in ('acute', 'day') or other  since date  until date or null means none  stamp time  arrives by stamp }
source raw.bills { id int  stay_id int  amount decimal [EUR]  stamp time  arrives by stamp }
each visit is one id from sql\"\"\"with acute as (
  select s.id, s.person, s.since, coalesce(s.until, s.since) as until, row_number() over (partition by s.person order by s.since) as place
  from raw.stays s where s.sort = 'acute' and s.until >= s.since and s.person is not null),
paid as (select a.id, a.person, a.place, count(*) as bills from acute a join raw.bills b on b.stay_id = a.id group by a.id, a.person, a.place having count(*) < 3)
select id, person, bills from paid where place <= 20\"\"\" { id int  person int  bills int } because 'the first 20 acute stays of a person with fewer than 3 bills, and none of the sort day; one without until ends on its first day' {
  measure visits = count()  measure bills_ = sum(bills)
}
table mart.v = visits, bills_ by person"""
story("what a text of SQL leaves out", TEXT, ("load", table("stays", id="int", person="int", sort="text", since="date", until="date?", stamp="time") + table("bills", id="int", stay_id="int", amount="dec", stamp="time")
      + rows("stays", *[(i, i % 7, "acute" if i % 5 else "day", DAY(i % 21), None if i % 6 == 0 else DAY(i % 21 + 3), "2026-04-01") for i in range(60)]) + rows("bills", *[(i, i % 45, 5, "2026-04-01") for i in range(100)])),
      ("stops", (LOOK, "visit, `acute`: of 60 rows are left out: 12 by `s.sort = 'acute'`, 10 by `s.until >= s.since` (10 because something is missing)",
                 "visit, `acute`: `row_number() over (partition by s.person order by s.since)` puts 32 of 40 rows at the same place as another one that says something else",
                 "visit, `paid`: the join leaves out 10 of 40 rows that find no partner in `b`", "visit, `paid`: the join with `b` makes 67 rows out of 30", "visit, `paid`: `count(*) < 3` leaves out 7 of 30 groups",
                 "visit: of 23 rows are left out: none by `place <= 20`", "visit: of 40 `id` in `acute` 17 are not there at the end, for example ")), ("silent", "s.person is not null", "`id` in `raw.", "`id` in `paid`"), ("refresh", None, "--seen"), asks=True)
# two that a blind author wrote, and that nobody told anything about: a clock without a minute in its hours is gone, and a cap in another unit
GONE = """
source raw.clocks { id int  shop int  sort kind in ('stop')  minutes int  KEY stamp time  arrives by stamp }
source raw.hours { shop int  opens int  closes int  stamp time  arrives by stamp }
each run is one id from sql\"\"\"with wanted as (select c.id, c.shop, c.minutes from raw.clocks c),
open as (select w.id, count(*) as days, max(least(40, w.minutes / 10.0)) as score, max(case when w.minutes > 400 then 'long' when w.minutes > 20 then 'middle' else 'short' end) as size
  from wanted w join raw.hours h on h.shop = w.shop and w.minutes between h.opens and h.closes group by w.id)
select id, days, score, size from open\"\"\" { id int  days int  score float  size text } because 'a clock counts on the days on which its shop is open; 10 minutes are one point, up to 40; more than 400 is long, more than 20 is middle' {
  capped = least(score, 50) because 'the board shows no more than 50'
  word = case when score > 30 then 'high' when score > 2 then 'fair' else 'low' end because 'the words of the board: 30 and 2'
  measure runs = count()  measure points = sum(score)
}
table mart.r = runs, points by size
table mart.w = runs by word
table mart.c = id, capped of each run"""
CLOCKS = table("clocks", id="int", shop="int", sort="text", minutes="int", stamp="time") + table("hours", shop="int", opens="int", closes="int", stamp="time") + rows("clocks", *[(i, i % 4, "stop", i, "2026-04-01") for i in range(1, 61)]) + rows("hours", *[(s, 0, 100 if s else 20, "2026-04-01") for s in range(4)])
story("what is gone at the end, and limits and conditions that nothing meets", [GONE.replace("KEY", ""), GONE.replace("KEY", "key id")], ("load", CLOCKS),
      ("stops", (LOOK, "run: of 60 `id` in `wanted` 10 are not there at the end, for example 24", "run, `open`: no row meets `when w.minutes > 400` (of 50)", "run, `open`: nothing comes near the limit of `least(40, w.minutes / 10.0)`: the highest is 5.9",
                 "run.word: no row meets `when score > 30` (of 50)", "run.capped: nothing comes near the limit of `least(score, 50)`: the highest is 5.9")), ("silent", "raw.clocks", "in `open`"),
      ("program", 1), ("stops", "run: of 60 `id` in `wanted` 10 are not there at the end"), ("silent", "`id` in `raw.clocks`"), asks=True)
story("a sum that a join repeats", """
source raw.stays { id int  price decimal [EUR]  since date  stamp time  arrives by stamp }
source raw.bills { id int  stay_id int  stamp time  arrives by stamp }
each night is one since from sql\"\"\"select s.since, sum(s.price) as total from raw.stays s left join raw.bills b on b.stay_id = s.id group by s.since\"\"\" { since date  total decimal [EUR] } because 'what the stays of a day cost' { time since  measure total_ = sum(total) }
table mart.n = total_ by day""", ("load", table("stays", id="int", price="dec", since="date", stamp="time") + table("bills", id="int", stay_id="int", stamp="time") + rows("stays", *[(i, 10, DAY(i), "2026-04-01") for i in range(20)]) + rows("bills", *[(i, i % 10, "2026-04-01") for i in range(30)])),
      ("stops", "night: the join with `b` makes 30 rows out of 10: `sum(s.price)` counts them all"), asks=True)


if __name__ == "__main__":
    main()
