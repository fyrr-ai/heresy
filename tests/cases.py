"""Small stories, each about one way in which a table could silently be wrong. Most of them were found by reviewers who tried to break the language.

cases.py <duck|click> [word in the name]
"""
import subprocess

from stories import CLICK, DUCK, engine, main, rows, story, table

BOOKINGS = table("bookings", id="int", day="date", stamp="time")
story("a night has its own day, not that of its booking", """
source raw.bookings { id int  day date  stamp time  arrives by stamp }
each booking is one id in raw.bookings { time day  measure bookings = count() }
each stay is one (booking, day) where day between booking.day and booking.day + 1 { measure nights = count() }
table mart.daily = bookings, nights by day
table mart.monthly = bookings, nights by month""",
      ("load", BOOKINGS + rows("bookings", (1, "2026-03-31", "2026-03-01"))), ("refresh", None),
      ("see", "select day, bookings, nights from mart.daily order by day", [["2026-03-31", 1, 1], ["2026-04-01", 0, 1]]),
      ("see", "select month, bookings, nights from mart.monthly order by month", [["2026-03-01", 1, 1], ["2026-04-01", 0, 1]]),
      ("load", rows("bookings", (2, "2026-04-01", "2026-03-02"))), ("refresh", None),
      ("see", "select day, bookings, nights from mart.daily order by day", [["2026-03-31", 1, 1], ["2026-04-01", 1, 2], ["2026-04-02", 0, 1]]))

LISTED = """
source raw.sales { id int  status state in ('open', 'paid', 'void')  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { counts when RULE  measure sales = count() }
table mart.count = sales
table mart.rows = id of each sale"""
story("another rule, and the list of the rows that count", [LISTED.replace("RULE", "status in ('open', 'paid') not ('void')"), LISTED.replace("RULE", "status in ('paid') not ('open', 'void')")],
      ("load", table("sales", id="int", status="text", stamp="time") + rows("sales", (1, "open", "2026-03-01"), (2, "paid", "2026-03-01"), (3, "void", "2026-03-01"))), ("refresh", None),
      ("see", "select id from mart.rows order by id", [[1], [2]]),
      ("says", "same", "other numbers in mart.count, mart.rows"), ("program", 1), ("refresh", None),
      ("see", "select id from mart.rows order by id", [[2]]), ("see", "select sales from mart.count", [[1]]),
      ("load", rows("sales", (1, "paid", "2026-03-02"), (4, "open", "2026-03-02"))), ("refresh", None),
      ("see", "select id from mart.rows order by id", [[1], [2]]))

story("a value called day that is not the time of the row", """
source raw.bookings { id int  day date  stamp time  arrives by stamp }
days in 'UTC'
each booking is one id in raw.bookings { time booked_day  booked_day = day(stamp)  measure bookings = count() }
each stay is one (booking, day) where day between booking.day and booking.day + 1 { measure nights = count() }
table mart.daily = bookings, nights by day""", ("refused", "day"))

story("rows without a group", """
source raw.sales { id int  team int or null  stamp time  arrives by stamp }
each sale is one id in raw.sales { measure sales = count() }
table mart.teams = sales by team""",
      ("load", table("sales", id="int", team="int?", stamp="time") + rows("sales", (1, None, "2026-03-01"))), ("refresh", None),
      ("load", rows("sales", (2, None, "2026-03-02"), (3, 7, "2026-03-02"))), ("refresh", None),
      ("see", "select team, sales from mart.teams order by sales", [[7, 1], [None, 2]]), old=True)
story("no group without a name", """
source raw.sales { id int  team int or null means none  stamp time  arrives by stamp }
each sale is one id in raw.sales { measure sales = count() }
table mart.teams = sales by team""", ("refused", "missing"))
story("only those that have a group", """
source raw.sales { id int  team int or null means none  stamp time  arrives by stamp }
each sale is one id in raw.sales { measure sales = count() }
table mart.teams = sales by team where team is not null""",
      ("load", table("sales", id="int", team="int?", stamp="time") + rows("sales", (1, None, "2026-03-01"))), ("refresh", None),
      ("load", rows("sales", (2, None, "2026-03-02"), (3, 7, "2026-03-02"))), ("refresh", None), ("see", "select team, sales from mart.teams", [[7, 1]]))

story("siblings without a group", """
days in 'UTC'
source raw.visits { visit_id int  email text or null  seen_at time  stamp time  arrives by stamp }
each visit is one visit_id in raw.visits { time day  day = day(seen_at)  first = day = min(day) per email  measure visits = count()  measure firsts = count() where first }
table mart.v = visits, firsts by day""",
      ("load", table("visits", visit_id="int", email="text?", seen_at="time", stamp="time") + rows("visits", (1, "a", "2026-03-01", "2026-03-01"), (2, None, "2026-03-02", "2026-03-01"))), ("refresh", None),
      ("load", rows("visits", (4, None, "2026-02-20", "2026-03-02"), (5, "a", "2026-02-20", "2026-03-02"))), ("refresh", None),
      ("see", "select day, visits, firsts from mart.v order by day", [["2026-02-20", 2, 2], ["2026-03-01", 1, 0], ["2026-03-02", 1, 0]]), old=True)
VISITS = """
days in 'UTC'
source raw.visits { visit_id int  email text or null means none  seen_at time  stamp time  arrives by stamp }
each visit is one visit_id in raw.visits { time day = day(seen_at)  first = FIRST  measure visits = count()  measure firsts = count() where first }
table mart.v = visits, firsts by day"""
story("those without a name are not one person", VISITS.replace("FIRST", "day = min(day) per email"), ("refused", "missing"))
story("everybody without a name is new", VISITS.replace("FIRST", "email is null or day = min(day) per email"),
      ("load", table("visits", visit_id="int", email="text?", seen_at="time", stamp="time") + rows("visits", (1, "a", "2026-03-01", "2026-03-01"), (2, None, "2026-03-02", "2026-03-01"))), ("refresh", None),
      ("load", rows("visits", (4, None, "2026-02-20", "2026-03-02"), (5, "a", "2026-02-20", "2026-03-02"))), ("refresh", None),
      ("see", "select day, visits, firsts from mart.v order by day", [["2026-02-20", 2, 2], ["2026-03-01", 1, 0], ["2026-03-02", 1, 1]]))
story("those without a name are left out", VISITS.replace("FIRST", "day = min(day) per email  counts when email is not null"),
      ("load", table("visits", visit_id="int", email="text?", seen_at="time", stamp="time") + rows("visits", (1, "a", "2026-03-01", "2026-03-01"), (2, None, "2026-03-02", "2026-03-01"))), ("refresh", None),
      ("see", "select day, visits, firsts from mart.v order by day", [["2026-03-01", 1, 1]]))

story("a key with a part that may be missing", """
source raw.visits { visit_id int  room text or null means none  day date  stamp time  arrives by stamp }
each stay is one visit_id, room in raw.visits latest by stamp { time day  measure stays = count() }
table mart.s = stays by day
table mart.rows = * of each stay""",
      ("load", table("visits", visit_id="int", room="text?", day="date", stamp="time") + rows("visits", (1, "x", "2026-03-01", "2026-03-01"), (2, None, "2026-03-02", "2026-03-01"))), ("refresh", None),
      ("load", rows("visits", (4, None, "2026-02-20", "2026-03-02"), (2, None, "2026-03-05", "2026-03-02"))), ("refresh", None),
      ("see", "select day, stays from mart.s order by day", [["2026-02-20", 1], ["2026-03-01", 1], ["2026-03-05", 1]]))

PAIRS = """
source raw.bookings { id int  day date  stamp time  arrives by stamp }
each booking is one id in raw.bookings { time day RULE }
each stay is one (booking, day) where day between booking.day and booking.day + 1 { measure nights = count() }
table mart.daily = nights by day"""
story("another rule about which bookings count changes their nights", [PAIRS.replace("RULE", ""), PAIRS.replace("RULE", " counts when id > 1")],
      ("load", BOOKINGS + rows("bookings", (1, "2026-03-01", "2026-03-01"), (2, "2026-03-05", "2026-03-01"))), ("refresh", None), ("program", 1), ("refresh", None),
      ("see", "select day, nights from mart.daily order by day", [["2026-03-05", 1], ["2026-03-06", 1]]))

LINES = """
source raw.orders { id int  day date  stamp time  arrives by stamp }
source raw.lines { id int  n int  amount int [EUR]  stamp time  arrives by stamp }
each order is one id in raw.orders { time day  total = sum(line.amount)  place = rank(total) per day by total desc  measure sold = sum(total) }
each line is one id, n in raw.lines, part of order { RULE }
table mart.sold = sold by day
table mart.rows = id, total, place of each order"""
story("another rule about which lines count changes their order", [LINES.replace("RULE", ""), LINES.replace("RULE", "counts when n > 1")],
      ("load", table("orders", id="int", day="date", stamp="time") + table("lines", id="int", n="int", amount="int", stamp="time") + rows("orders", (1, "2026-03-01", "2026-03-01")) + rows("lines", (1, 1, 10, "2026-03-01"), (1, 2, 5, "2026-03-01"))),
      ("refresh", None), ("program", 1), ("refresh", None), ("see", "select day, sold from mart.sold", [["2026-03-01", 5]]))

story("an order whose line waits for its price waits too", """
source raw.sales { id int  day date  stamp time  arrives by stamp }
source raw.lines { id int  n int  qty int [piece]  stamp time  arrives by stamp }
source raw.prices { n int  price int [EUR/piece]  stamp time  arrives by stamp }
each rate is one n in raw.prices latest by stamp
each sale is one id in raw.sales {
  time day
  amount = sum(line.cost)
  dearest = max(line.cost)
  measure revenue = sum(amount)
  measure top = max(dearest)
  measure sales = count()
}
each line is one id, n in raw.lines, part of sale {
  -> rate or wait
  cost = qty * rate.price
  whole = sum(cost) per id
  share = cost / whole
  measure lines_known = sum(whole / whole)
}
table mart.totals = complete(revenue) as total, revenue as so_far, waiting(revenue) as pending, complete(top) as top, sales by day
table mart.lines = id, n, cost, whole of each line""".replace("  measure lines_known = sum(whole / whole)\n", ""),
      ("load", table("sales", id="int", day="date", stamp="time") + table("lines", id="int", n="int", qty="int", stamp="time") + table("prices", n="int", price="int", stamp="time")
       + rows("sales", (1, "2026-03-01", "2026-03-01"), (2, "2026-03-01", "2026-03-01"), (3, "2026-03-02", "2026-03-01")) + rows("lines", (1, 1, 1, "2026-03-01"), (1, 2, 2, "2026-03-01"), (2, 1, 3, "2026-03-01")) + rows("prices", (1, 10, "2026-03-01"))), ("refresh", None),
      ("see", "select day, total, so_far, pending, top, sales from mart.totals order by day", [["2026-03-01", None, 30, 1, None, 2], ["2026-03-02", 0, 0, 0, None, 1]]),
      ("see", "select id, n, cost, whole from mart.lines order by id, n", [[1, 1, 10, None], [1, 2, None, None], [2, 1, 30, 30]]),
      ("load", rows("prices", (2, 100, "2026-03-02"))), ("refresh", None),
      ("see", "select day, total, so_far, pending, top, sales from mart.totals order by day", [["2026-03-01", 240, 240, 0, 200, 2], ["2026-03-02", 0, 0, 0, None, 1]]))

story("the last level of a thing waits", """
source raw.stock { item int  day date  units int at day [piece]  stamp time  arrives by stamp }
source raw.prices { item int  price int [EUR/piece]  stamp time  arrives by stamp }
each price is one item in raw.prices
each level is one item, day in raw.stock { time day  -> price or wait  worth = units * price.price  measure stock = sum(worth) at last day per item }
table mart.stock = complete(stock) as stock, waiting(stock) as pending by month""",
      ("load", table("stock", item="int", day="date", units="int", stamp="time") + table("prices", item="int", price="int", stamp="time") + rows("stock", (1, "2026-03-01", 4, "2026-03-01"), (2, "2026-03-01", 5, "2026-03-01")) + rows("prices", (1, 2, "2026-03-01"))), ("refresh", None),
      ("see", "select month, stock, pending from mart.stock", [["2026-03-01", None, 1]]), ("load", rows("prices", (2, 10, "2026-03-02"))), ("refresh", None),
      ("see", "select month, stock, pending from mart.stock", [["2026-03-01", 58, 0]]))

story("the group of a sibling may be missing", """
source raw.teams { team int  town text }
source raw.sales { id int  team int  amount int [EUR] }
each team is one team in raw.teams
each sale is one id in raw.sales { -> team or missing  share = sum(amount) per team.town }
table mart.t = * of each sale""", ("refused", "missing"))

story("the period before the first one has nothing", """
source raw.sales { id int  day date  amount int [EUR] or null means none }
each sale is one id in raw.sales { time day  measure sales = count()  measure typical = avg(amount) where amount is not null }
table mart.daily = previous(sales) as prior, previous(typical) as prior_typical by day""",
      ("load", table("sales", id="int", day="date", amount="int?") + rows("sales", (1, "2026-03-01", 5), (2, "2026-03-03", 7))), ("refresh", None),
      ("see", "select day, prior, prior_typical from mart.daily order by day", [["2026-03-01", 0, None], ["2026-03-03", 0, None]]))

CURRENCY = """
source raw.bills { id int  day date  currency text  amount int [currency] }
each bill is one id in raw.bills { time day  measure paid = sum(amount) }
table mart.sales = ITEMS"""
for n, items, rule in [("a total over currencies", "paid, paid per all as grand by currency", "currency"), ("a total per day over currencies", "paid, paid per day as grand by currency, day", "currency"),
                       ("a place among currencies", "paid, rank(paid) per all as place by currency", "currency"), ("a place among currencies, day by day", "paid, rank(paid) per day as place by currency, day", "currency")]:
    story(n, CURRENCY.replace("ITEMS", items), ("refused", rule))
story("a total within one currency", CURRENCY.replace("ITEMS", "paid, paid per currency as grand, rank(paid) per currency as place, running(paid) per currency as so_far by currency, day"),
      ("load", table("bills", id="int", day="date", currency="text", amount="int") + rows("bills", (1, "2026-03-01", "USD", 10), (2, "2026-03-02", "USD", 50), (3, "2026-03-02", "CZK", 7))), ("refresh", None),
      ("see", "select currency, day, paid, grand, place, so_far from mart.sales order by currency, day", [["CZK", "2026-03-02", 7, 7, 1, 7], ["USD", "2026-03-01", 10, 60, 2, 10], ["USD", "2026-03-02", 50, 60, 1, 60]]))

story("a partner is found whether it counts or not", """
source raw.towns { tid int }
source raw.staff { sid int  tid int }
source raw.jobs { id int  sid int }
each town is one tid in raw.towns
each worker is one sid in raw.staff { -> town or missing  measure workers = count()  counts when town.tid is not null }
each job is one id in raw.jobs { -> worker or missing  measure jobs = count()  counts when worker.sid is not null and worker.tid > 0 }
table mart.work = jobs by worker.sid
table mart.staff = workers by sid""",
      ("load", table("towns", tid="int") + table("staff", sid="int", tid="int") + table("jobs", id="int", sid="int") + rows("staff", (1, 1)) + rows("jobs", (1, 1), (2, 9))), ("refresh", None),
      ("see", "select sid, jobs from mart.work", [[1, 1]]), ("see", "select count(*) as n from mart.staff", [[0]]))

BESIDE = """
source raw.orders { order_id int  customer_id int  day date  amount decimal [EUR]  status state in ('paid', 'void')  loaded_at time  arrives by loaded_at }
source raw.lines { order_id int  line_no int  value decimal [EUR]  loaded_at time  arrives by loaded_at }
source raw.payments { payment_id int  order_id int  paid decimal [EUR]  loaded_at time  arrives by loaded_at }
each order is one order_id in raw.orders {
  time day
  first_day = min(day) per customer_id
  place     = row(order_id) per customer_id by day
  since     = first_day else day
  total     = sum(line.value)
  counts when status in ('paid') not ('void')
  measure orders = count()
}
each line is one order_id, line_no in raw.lines, part of order { measure value = sum(value) }
each payment is one payment_id in raw.payments { -> order or missing  measure paid = sum(paid) }
"""
BESIDE_ROWS = table("orders", order_id="int", customer_id="int", day="date", amount="dec", status="text", loaded_at="time") + table("lines", order_id="int", line_no="int", value="dec", loaded_at="time") + table("payments", payment_id="int", order_id="int", paid="dec", loaded_at="time")
STAMP = "2026-02-01 00:00:00"
story("an order that does not count is there for its payment, beside values over other orders", BESIDE + """
table mart.p = payment_id, order.amount as amount, order.first_day as first_day, order.place as place, order.since as since, order.total as total of each payment
table mart.o = order_id, place of each order""",
      ("load", BESIDE_ROWS + rows("orders", (1, 7, "2026-01-01", 10, "void", STAMP), (2, 7, "2026-01-02", 20, "paid", STAMP), (3, 7, "2026-01-03", 30, "paid", STAMP)) + rows("lines", (1, 1, 11, STAMP), (2, 1, 21, STAMP)) + rows("payments", (1, 1, 5, STAMP), (2, 2, 5, STAMP), (3, 3, 5, STAMP), (9, 99, 5, STAMP))), ("refresh", None),
      ("see", "select payment_id, cast(amount as int) as a, cast(first_day as varchar) as f, place, cast(since as varchar) as s, cast(total as int) as t from mart.p order by payment_id",
       [[1, 10, None, None, "2026-01-01", 11], [2, 20, "2026-01-02", 1, "2026-01-02", 21], [3, 30, "2026-01-02", 2, "2026-01-02", 0], [9, None, None, None, None, None]]),
      ("see", "select order_id, place from mart.o order by order_id", [[2, 1], [3, 2]]), on=("duck",))
story("an order that does not count is there for its payment, on both engines", BESIDE + """
table mart.p = payment_id, order.amount as amount, order.total as total, order.place as place of each payment""",
      ("load", BESIDE_ROWS + rows("orders", (1, 7, "2026-01-01", 10, "void", STAMP), (2, 7, "2026-01-02", 20, "paid", STAMP)) + rows("payments", (1, 1, 5, STAMP), (2, 2, 5, STAMP))), ("refresh", None),
      ("see", "select payment_id, place from mart.p where amount is not null and total is not null order by payment_id", [[1, None], [2, 1]]),
      ("load", rows("orders", (3, 7, "2025-12-31", 5, "paid", "2026-02-02 00:00:00"))), ("refresh", None), ("see", "select payment_id, place from mart.p order by payment_id", [[1, None], [2, 2]]))
story("a total of everything when there is nothing", BESIDE + """
table mart.one = orders
table mart.two = orders, paid
table mart.three = orders, paid when orders > 0""", ("load", BESIDE_ROWS), ("refresh", None), ("see", "select orders from mart.one", [[0]]), ("see", "select orders, cast(paid as int) as paid from mart.two", [[0, 0]]), ("see", "select count(*) as n from mart.three", [[0]]),
      ("load", rows("payments", (1, 1, 5, STAMP))), ("refresh", None), ("see", "select orders, cast(paid as int) as paid from mart.two", [[0, 5]]))

NIGHTS = """
days in 'ZONE'
source raw.visits { id int  town text  seen_at time  loaded_at time  arrives by loaded_at }
each visit is one id in raw.visits { measure late = count() where hour(seen_at) < 6 }
table mart.towns = late by town
"""
story("in another zone it is another hour", [NIGHTS.replace("ZONE", "UTC"), NIGHTS.replace("ZONE", "Asia/Tokyo")],
      ("load", table("visits", id="int", town="text", seen_at="time", loaded_at="time") + rows("visits", (1, "A", "2026-01-05 02:00:00", STAMP), (2, "A", "2026-01-05 19:00:00", STAMP), (3, "A", "2026-01-05 20:00:00", STAMP))), ("refresh", None), ("see", "select late from mart.towns", [[1]]),
      ("says", "same", "other numbers in mart.towns"), ("program", 1), ("refresh", "mart_towns" if engine == "click" else "mart.towns"), ("see", "select late from mart.towns", [[2]]))

EVENTS = """
source raw.events { id int  amount int  stamp STAMP  arrives by stamp }
each event is one id in raw.events { measure events = count()  measure sum_amount = sum(amount) }
table mart.totals = events by id
table mart.all = events, sum_amount by id"""
story("the first row of all is as old as the clock", EVENTS.replace("STAMP", "time"),
      ("load", table("events", id="int", amount="int", stamp="time")), ("refresh", None), ("load", rows("events", (1, 5, "1970-01-01 00:00:00"))), ("refresh", None), ("see", "select id, events from mart.totals", [[1, 1]]))
story("rows that arrive with the time of the last ones", EVENTS.replace("STAMP", "date"),
      ("load", table("events", id="int", amount="int", stamp="date") + rows("events", (1, 5, "2026-03-01"), (2, 5, "2026-03-02"))), ("refresh", None),
      ("load", rows("events", (3, 5, "2026-03-02"))), ("refresh", None), ("silent", "behind"), ("see", "select id, events from mart.totals order by id", [[1, 1], [2, 1], [3, 1]]),
      ("refresh", None), ("load", rows("events", (4, 5, "2026-03-01"))), ("refresh", "behind the newest"), ("see", "select count(*) as n from mart.totals", [[4]]))
story("rows without a time of arrival", EVENTS.replace("STAMP", "time"),
      ("load", table("events", id="int", amount="int", stamp="time?") + rows("events", (1, 5, "2026-03-01"))), ("refresh", None), ("load", rows("events", (2, 5, None))), ("stops", "without a time of arrival"))
story("arrivals that are numbers", EVENTS.replace("STAMP", "int"),
      ("load", table("events", id="int", amount="int", stamp="int") + rows("events", (1, 5, 10), (2, 6, 11))), ("refresh", None), ("load", rows("events", (3, 7, 12))), ("refresh", None), ("see", "select id, sum_amount from mart.all order by id", [[1, 5], [2, 6], [3, 7]]))

story("a rule about a partner is asked again when the partner changes", """
source raw.bills { id int  who int  amount int  stamp time  arrives by stamp }
source raw.limits { who int  cap int  stamp time  arrives by stamp }
each budget is one who in raw.limits latest by stamp
each bill is one id in raw.bills { -> budget  require amount <= budget.cap 'over limit'  measure due = sum(amount) }
table mart.cost = due by budget.cap""",
      ("load", table("bills", id="int", who="int", amount="int", stamp="time") + table("limits", who="int", cap="int", stamp="time") + rows("bills", (1, 1, 100, "2026-03-01"), (2, 2, 100, "2026-03-01")) + rows("limits", (1, 120, "2026-03-01"), (2, 500, "2026-03-01"))), ("refresh", None),
      ("load", rows("limits", (2, 400, "2026-03-02"))), ("refresh", None), ("load", rows("limits", (1, 90, "2026-03-03"))), ("stops", "over limit"), ("see", "select cap, due from mart.cost order by cap", [[120, 100], [400, 100]]))

story("a partner that must exist goes away", """
source raw.bills { id int  who int  amount int  stamp time  arrives by stamp }
source raw.people { who int  town text  gone bool  stamp time  arrives by stamp }
each person is one who in raw.people latest by stamp where not gone
each bill is one id in raw.bills { -> person  measure due = sum(amount) }
table mart.cost = due by person.town""",
      ("load", table("bills", id="int", who="int", amount="int", stamp="time") + table("people", who="int", town="text", gone="bool", stamp="time") + rows("bills", (1, 1, 100, "2026-03-01")) + rows("people", (1, "x", False, "2026-03-01"))), ("refresh", None),
      ("load", rows("people", (1, "x", True, "2026-03-02"))), ("stops", "without its person"), ("see", "select town, due from mart.cost", [["x", 100]]))

story("two rows for one key out of SQL", """
each team is one id from sql 'select 1 as id, 2 as size union all select 1 as id, 3 as size' { id int  size int } { measure teams = count() }
table mart.totals = teams by id""", ("stops", "several rows for one team"))
story("a missing value out of SQL", """
each team is one id from sql 'select 1 as id, cast(null as Nullable(Int64)) as size' { id int  size int } { measure teams = count() }
table mart.totals = teams by id""" if engine == "click" else """
each team is one id from sql 'select 1 as id, cast(null as bigint) as size' { id int  size int } { measure teams = count() }
table mart.totals = teams by id""", ("stops", "empty values"))

DATED = """
source raw.bills { id int  day date }
each bill is one id in raw.bills { time day  price = 1  RULES  measure paid = sum(price) }
table mart.sales = paid by day"""
story("dated values out of order", DATED.replace("RULES", "since 2026-04-01 price = 3  since 2026-03-01 price = 2"), ("refused", "one-definition"))
story("two values since one day", DATED.replace("RULES", "since 2026-04-01 price = 3  since 2026-04-01 price = 2"), ("refused", "one-definition"))
story("dated values in order", DATED.replace("RULES", "until 2026-01-01 price = 0  since 2026-03-01 price = 2  since 2026-04-01 until 2026-05-01 price = 3"),
      ("load", table("bills", id="int", day="date") + rows("bills", (1, "2025-12-31"), (2, "2026-01-01"), (3, "2026-03-31"), (4, "2026-04-30"), (5, "2026-05-01"))), ("refresh", None),
      ("see", "select day, paid from mart.sales order by day", [["2025-12-31", 0], ["2026-01-01", 1], ["2026-03-31", 2], ["2026-04-30", 3], ["2026-05-01", 2]]))

story("only some days of a span", """
source raw.bookings { id int  day date  last_weekday int  stamp time  arrives by stamp }
each booking is one id in raw.bookings latest by stamp
each stay is one (booking, day) where day between booking.day and booking.day + 9 and weekday(day) <= booking.last_weekday { measure nights = count() }
table mart.daily = nights by day""",
      ("load", table("bookings", id="int", day="date", last_weekday="int", stamp="time") + rows("bookings", (1, "2026-03-06", 5, "2026-03-01"))), ("refresh", None),
      ("see", "select count(*) as n, min(day) as a, max(day) as b from mart.daily", [[6, "2026-03-06", "2026-03-13"]]),
      ("load", rows("bookings", (1, "2026-03-06", 6, "2026-03-02"))), ("refresh", None), ("see", "select count(*) as n, max(day) as b from mart.daily", [[8, "2026-03-14"]]),
      ("load", rows("bookings", (1, "2026-03-08", 6, "2026-03-03"))), ("refresh", None), ("see", "select count(*) as n, min(day) as a, max(day) as b from mart.daily", [[8, "2026-03-09", "2026-03-17"]]))

story("a span gets shorter, longer, moves, and ends", """
source raw.subs { id int  first date  last date  plan text  live int  stamp time  arrives by stamp }
each sub is one id in raw.subs latest by stamp { counts when live = 1 }
each sub_day is one (sub, day) where day between sub.first and sub.last { plan = sub.plan  measure subs = count() }
table mart.subs = subs by day, plan
table mart.ids = sub_days by id
measure sub_days = subs""",
      ("load", table("subs", id="int", first="date", last="date", plan="text", live="int", stamp="time") + rows("subs", (1, "2026-03-01", "2026-03-05", "a", 1, "2026-03-01"), (2, "2026-03-01", "2026-03-03", "a", 1, "2026-03-01"), (3, "2026-03-02", "2026-03-02", "b", 1, "2026-03-01"))), ("refresh", None),
      ("load", rows("subs", (1, "2026-03-02", "2026-03-04", "a", 1, "2026-03-02"), (2, "2026-02-27", "2026-03-06", "a", 1, "2026-03-02"))), ("refresh", None), ("see", "select id, sub_days from mart.ids order by id", [[1, 3], [2, 8], [3, 1]]),
      ("load", rows("subs", (1, "2026-04-01", "2026-04-02", "a", 1, "2026-03-03"), (2, "2026-02-27", "2026-03-06", "b", 1, "2026-03-03"), (3, "2026-03-02", "2026-03-02", "b", 0, "2026-03-03"))), ("refresh", None), ("see", "select id, sub_days from mart.ids order by id", [[1, 2], [2, 8]]),
      ("load", rows("subs", (1, "2026-04-03", "2026-04-02", "a", 1, "2026-03-04"), (3, "2026-03-02", "2026-03-03", "b", 1, "2026-03-04"))), ("refresh", None), ("see", "select id, sub_days from mart.ids order by id", [[2, 8], [3, 2]]))

LOADS = table("bills", id="int", currency="text", amount="int", stamp="time") + rows("bills", *[(i, "EUR", 100 + i, "2026-03-01") for i in range(40)])
UNIT = """
source raw.bills { id int  currency text  amount int [currency]  stamp time  arrives by stamp }
each bill is one id in raw.bills { measure paid = sum(amount) }
table mart.paid = paid by currency"""
story("a stop about a unit holds until somebody looked", UNIT, ("load", LOADS), ("refresh", None), ("load", rows("bills", *[(100 + i, "EUR", 11000 + i, "2026-03-02") for i in range(5)])), ("stops", "did its unit change"),
      ("load", rows("bills", *[(200 + i, "EUR", 100 + i, "2026-03-03") for i in range(30)])), ("stops", "did its unit change"),
      ("accept", None), ("load", rows("bills", *[(300 + i, "EUR", 100 + i, "2026-03-04") for i in range(30)])), ("refresh", None))

QUOTED = 'create table raw."Order Lines"("Order ID" X, "by" X, "props.key" Y, "end" X, "a=b,c" X, stamp Z)ENGINE;\n'
QUOTED = QUOTED.replace("X", "Int64" if engine == "click" else "BIGINT").replace("Y", "String" if engine == "click" else "VARCHAR").replace("Z", "DateTime64(3, 'UTC')" if engine == "click" else "TIMESTAMP").replace("ENGINE", " engine = MergeTree order by tuple()" if engine == "click" else "")
# what a source is usually like: loads by the hour, small loads, columns that are always new
def every_hour(name, first, hours, stations):
    """`stations` readings in each hour since `first`."""
    n = hours * stations
    if engine == "click": return f"insert into raw.{name} select number % {stations}, toDateTime64('{first}', 3, 'UTC') + intDiv(number, {stations}) * 3600, 5 + number % 7 from numbers({n});\n"
    return f"insert into raw.{name} select r % {stations}, timestamp '{first}' + interval (r // {stations}) hour, 5 + r % 7 from range({n}) as t(r);\n"

HOURLY = """
days in 'UTC'
source raw.readings { station int  read_at time  degrees decimal  arrives by read_at }
each reading is one station, read_at in raw.readings { time day = day(read_at)  measure readings = count() }
table mart.days = readings by day
"""
story("a source that comes by the hour", HOURLY, ("load", table("readings", station="int", read_at="time", degrees="dec") + every_hour("readings", "2026-02-01 00:00:00", 24 * 43 + 10, 12)), ("refresh", None, "--now=2026-03-16T09:30"),
      ("load", every_hour("readings", "2026-03-16 10:00:00", 1, 12)), ("refresh", None, "--now=2026-03-16T10:30"), ("silent", "note"),
      ("load", every_hour("readings", "2026-03-16 11:00:00", 1, 5)), ("refresh", "fewer new rows", "--now=2026-03-16T11:30"),
      ("refresh", "nothing has arrived", "--now=2026-03-16T12:30"))

INVOICE = """
source raw.lines { id int  invoice text  article int  amount decimal  country text  loaded_at time  arrives by loaded_at }
each line is one id in raw.lines { measure lines = count() }
table mart.countries = lines by country
"""
def of_day(day, invoices, n=12, countries=3, article=lambda i: i % 5): return rows("lines", *[(1000 * day + i, f"I{1000 * day + i % invoices}", article(i), 100 + (i * 37 + day * 11) % 90, ["CZ", "DE", "AT"][(i + day) % countries], f"2026-0{1 + day // 28}-{1 + day % 28:02} 08:00:00") for i in range(n)])
INVOICES = table("lines", id="int", invoice="text", article="int", amount="dec", country="text", loaded_at="time") + "".join(of_day(d, 2) for d in range(40))
story("all lines of a load belong to one invoice", INVOICE, ("load", INVOICES), ("refresh", None), ("load", of_day(41, 1)), ("refresh", None), ("load", of_day(42, 2, n=24, countries=1)), ("refresh", "note: raw.lines.country is the same in all new rows"))

QUOTES = """
source raw.quotes { currency text  day date  per_unit decimal  loaded_at time  arrives by loaded_at }
each quote is one currency, day in raw.quotes { measure highest = max(per_unit) }
table mart.highest = highest by currency
"""
def quotes(day, rate=lambda i: 1 + i): return rows("quotes", *[(c, f"2026-0{1 + day // 28}-{1 + day % 28:02}", rate(i), f"2026-0{1 + day // 28}-{1 + day % 28:02} 20:00:00") for i, c in enumerate(["USD", "GBP", "CHF", "JPY", "CZK", "CAD", "PLN"])])
story("seven rates, all of them 0", QUOTES, ("load", table("quotes", currency="text", day="date", per_unit="dec", loaded_at="time") + "".join(quotes(d) for d in range(40))), ("refresh", None),
      ("load", quotes(41)), ("refresh", None), ("load", quotes(42, lambda i: 0)), ("stops", "per_unit is empty or 0"))

story("names that need quotes", """
source raw."Order Lines" { "Order ID" int  "by" int  "props.key" text  "end" int  "a=b,c" int [EUR]  stamp time  arrives by stamp }
each line is one "Order ID" in raw."Order Lines" latest by stamp { counts when "end" > 0  "is it" = "by" = 1  measure total = sum("a=b,c") }
each copy is one "Order ID" from sql \"""select x."Order ID", x."by" as "from" from raw."Order Lines" as x where x."end" > 0\""" { "Order ID" int  "from" int } { measure copies = count() }
table mart."By Key" = total as "Total, EUR" by "props.key"
table mart.copies = copies by "from"
table mart.lines = "Order ID", "by", "is it", "a=b,c" of each line""",
      ("load", QUOTED + "insert into raw.\"Order Lines\" values (1, 1, 'x', 1, 10, '2026-03-01'), (2, 0, 'y', 1, 20, '2026-03-01'), (3, 0, 'y', 0, 40, '2026-03-01');"), ("refresh", None),
      ("see", 'select "props.key", "Total, EUR" from mart."By Key" order by "props.key"', [["x", 10], ["y", 20]]),
      ("load", "insert into raw.\"Order Lines\" values (3, 1, 'y', 1, 41, '2026-03-02');"), ("refresh", None),
      ("see", 'select "props.key", "Total, EUR" from mart."By Key" order by "props.key"', [["x", 10], ["y", 61]]), ("see", 'select "from", copies from mart.copies order by "from"', [[0, 1], [1, 2]]), ("still", None))

# every word that one of the engines gives a meaning is a name like any other
WORDS = sorted({w.lower() for c in ([DUCK, "-no-agent", "-list", "-noheader", "-c", "select keyword_name from duckdb_keywords()"], [CLICK, "local", "-q", "select keyword from system.keywords where match(keyword, '^[A-Za-z_]+$')"]) for w in subprocess.run(c, capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout.split()} - {"id", "stamp", "amount"})
story("every word of SQL is a name", """
source raw.sales { id int  amount int  stamp time  arrives by stamp }
each sale is one id in raw.sales { WORDS }
table mart.words = id, NAMES of each sale
table mart.groups = SUMS by "left", "from"
""".replace("WORDS", "\n".join(f'"{w}" = amount + {i}' for i, w in enumerate(WORDS))).replace("NAMES", ", ".join(f'"{w}"' for w in WORDS)).replace("SUMS", "sales").replace("{ \"", "{ measure sales = count()\n\"", 1),
      ("load", table("sales", id="int", amount="int", stamp="time") + rows("sales", (1, 1000, "2026-03-01"))), ("refresh", None),
      ("see", "select * from mart.words", [[1, *range(1000, 1000 + len(WORDS))]]), ("see", 'select "left", "from", sales from mart.groups', [[1000 + WORDS.index("left"), 1000 + WORDS.index("from"), 1]]))

story("a link by a column that is not there", """
source raw.orders { id int }
source raw.lines { order_id int  no int  amount int }
each order is one id in raw.orders
each line is one order_id, no in raw.lines, part of order { measure m = sum(amount) }
table mart.t = m by order_id""", ("refused", "one-partner"))
for name, key, other in (("a line has a number of its own beside that of its order", "order_id, id", "id"), ("a line has a number of its own, and it is no key", "no", "id"), ("a line has a number of its own beside that of its order, within a shop", "shop, order_no, no", "shop, no")):
    columns = " ".join(f"{c} int" for c in dict.fromkeys(["no", *key.split(", "), *(["order_id", "id"] if other == "id" else [])]))
    story(name, f"""
source raw.orders {{ {" ".join(c + " int" for c in other.split(", "))} }}
source raw.lines {{ {columns}  amount int }}
each order is one {other} in raw.orders
each line is one {key} in raw.lines {{ -> order  measure m = sum(amount) }}
table mart.t = m""", ("refused", "one-partner"))
story("a link by a time where a day is wanted", """
source raw.rates { currency text  day date  rate decimal }
source raw.bills { id int  currency text  at time  amount decimal }
each rate is one currency, day in raw.rates
each bill is one id in raw.bills { -> rate(currency, at) or wait  measure m = sum(amount * rate.rate) }
table mart.t = m by currency""", ("refused", "one-partner"))


BILL = """
source raw.bills { id int  day date  amount decimal [EUR]  discount decimal [EUR] or null DISCOUNT  rebate decimal [EUR] or null means unknown  coupon text or null means none
                   sent date or null means none  paid state in ('yes', 'no', 'gone')  stamp time  arrives by stamp }
each bill is one id in raw.bills latest by stamp {
  time day
  counts when paid in ('yes', 'no') not ('gone')
  days = case when sent is not null then sent - day end
  measure bills = count()
  measure net = sum(amount - discount)
  measure due = sum(amount - rebate)
  measure coupons = count(distinct coupon)
  measure last_sent = max(sent) where sent is not null
  measure unsent = count() where sent is null or sent > day + 5
}
table mart.b = bills, net, due, waiting(due) as waiting, coupons, last_sent, unsent by day"""
BILLS = table("bills", id="int", day="date", amount="dec", discount="dec?", rebate="dec?", coupon="text?", sent="date?", paid="text", stamp="time")
story("what a missing value means", [BILL.replace("DISCOUNT", "means 0"), BILL.replace("DISCOUNT", "means 10")],
      ("load", BILLS + rows("bills", (1, "2026-03-01", 100, None, None, None, None, "yes", "2026-03-01"), (2, "2026-03-01", 100, 20, 5, "a", "2026-03-02", "no", "2026-03-01"),
                            (3, "2026-03-01", 100, 20, 5, "a", "2026-03-20", "gone", "2026-03-01"))), ("refresh", None),
      ("see", "select bills, cast(net as int), cast(due as int), waiting, coupons, last_sent, unsent from mart.b", [[2, 180, 95, 1, 1, "2026-03-02", 1]]),
      ("load", rows("bills", (1, "2026-03-01", 100, None, 0, "b", "2026-03-09", "yes", "2026-03-02"))), ("refresh", None),
      ("see", "select bills, cast(net as int), cast(due as int), waiting, coupons, last_sent, unsent from mart.b", [[2, 180, 195, 0, 2, "2026-03-09", 1]]),
      ("program", 1), ("refresh", None), ("see", "select bills, cast(net as int) from mart.b", [[2, 170]]))
story("the same said in the condition and in the column", [BILL.replace("DISCOUNT", "means 0"), BILL.replace("DISCOUNT", "means 0").replace("days = case when sent is not null then sent - day end", "days = case when sent is null then null else sent - day end")],
      ("says", "same", "the same by definition"))
story("another meaning of a missing value is another number", [BILL.replace("DISCOUNT", "means 0"), BILL.replace("DISCOUNT", "means 10")], ("says", "same", "other numbers in"))

OLD_RATE = """
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
source raw.bills { id int  day date  currency text  amount decimal [currency]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each bill is one id in raw.bills { -> rate as of day AGE or wait  time day  measure m = sum(amount * rate.rate) }
table mart.t = m, waiting(m) as waiting by day"""
story("a rate that is too old is not there", [OLD_RATE.replace("AGE", "up to 3 days"), OLD_RATE.replace("AGE", "however old")],
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", currency="text", amount="dec", stamp="time") + rows("rates", ("USD", "2026-03-01", 2, "2026-03-01"))
       + rows("bills", (1, "2026-03-04", "USD", 10, "2026-03-05"), (2, "2026-03-05", "USD", 10, "2026-03-05"))), ("refresh", None),
      ("see", "select day, cast(m as int), waiting from mart.t order by day", [["2026-03-04", 20, 0], ["2026-03-05", 0, 1]]),
      ("load", rows("rates", ("USD", "2026-03-02", 2.1, "2026-03-06"))), ("refresh", None),
      ("see", "select day, cast(m as int), waiting from mart.t order by day", [["2026-03-04", 21, 0], ["2026-03-05", 21, 0]]),
      ("load", rows("bills", (3, "2026-03-09", "USD", 10, "2026-03-09"))), ("refresh", None),
      ("see", "select day, cast(m as int), waiting from mart.t order by day", [["2026-03-04", 21, 0], ["2026-03-05", 21, 0], ["2026-03-09", 0, 1]]),
      ("program", 1), ("refresh", None), ("see", "select day, cast(m as int), waiting from mart.t order by day", [["2026-03-04", 21, 0], ["2026-03-05", 21, 0], ["2026-03-09", 21, 0]]))
story("how old a rate may be is a part of the number", [OLD_RATE.replace("AGE", "up to 3 days"), OLD_RATE.replace("AGE", "however old")], ("says", "same", "other numbers in"))
story("a thing whose partner has the name of the column", """
source raw.sorts { sort text  title text }
source raw.toys { id int  sort text  stamp time  arrives by stamp }
each sort is one sort in raw.sorts
each toy is one id in raw.toys { -> sort or missing  title = sort.title else '?'  measure toys = count() }
table mart.t = toys by title
table mart.k = toys by sort""",
      ("load", table("sorts", sort="text", title="text") + table("toys", id="int", sort="text", stamp="time") + rows("sorts", ("a", "A")) + rows("toys", (1, "a", "2026-03-01"), (2, "b", "2026-03-01"))), ("refresh", None),
      ("see", "select title, toys from mart.t order by title", [["?", 1], ["A", 1]]), ("load", rows("toys", (3, "a", "2026-03-02"))), ("refresh", None),
      ("see", "select title, toys from mart.t order by title", [["?", 1], ["A", 2]]), ("see", "select sort, toys from mart.k order by sort", [["a", 2], ["b", 1]]))
story("the larger of two when one is missing", """
days in 'UTC'
source raw.toys { id int  a int or null means none  b int  sent time or null means none }
each toy is one id in raw.toys { most = greatest(a, b)  least_ = least(a, 5)  hours = least(hours(sent - 2026-03-01), 24) }
table mart.t = id, most, least_ as least of each toy""".replace("  hours = least(hours(sent - 2026-03-01), 24)", ""),
      ("load", table("toys", id="int", a="int?", b="int", sent="time?") + rows("toys", (1, 7, 3, None), (2, None, 3, None), (3, 1, 9, None))), ("refresh", None),
      ("see", "select id, most, least from mart.t order by id", [[1, 7, 5], [2, None, None], [3, 9, 1]]), old=True)
story("two columns with one name", """
source raw.toys { id int  a int  b int }
each toy is one id in raw.toys
table mart.t = id, a, b as a of each toy""", ("refused", "one-definition"))

PAID = """
source raw.orders { id int  day date  amount decimal [EUR]  stamp time  arrives by stamp }
source raw.payments { payment_id int  order_id int  paid_on date  amount decimal [EUR]  stamp time  arrives by stamp }
each order is one id in raw.orders latest by stamp { time day  measure revenue = sum(amount) }
each payment is one payment_id in raw.payments latest by stamp { id = order_id  time paid_on  measure paid = sum(amount) }
table mart.daily = revenue by day
require RULE"""
MONEY = table("orders", id="int", day="date", amount="dec", stamp="time") + table("payments", payment_id="int", order_id="int", paid_on="date", amount="dec", stamp="time")
FOUR = MONEY + rows("orders", *[(n, "2026-03-01", 50, "2026-03-01") for n in (1, 2, 3, 4)]) + rows("payments", (1, 1, "2026-03-02", 50, "2026-03-02"), (2, 2, "2026-03-02", 50, "2026-03-02"))
story("one bill is paid twice and another one never, the totals agree", PAID.replace("RULE", "revenue = paid by id after 5 days 'finance counts the same money'"),
      ("load", FOUR), ("refresh", None), ("load", rows("payments", (3, 3, "2026-03-03", 50, "2026-03-03"), (4, 3, "2026-03-03", 50, "2026-03-03"))), ("refresh", None),
      ("load", rows("orders", (5, "2026-03-08", 50, "2026-03-08"))),
      ("stops", "finance counts the same money: `revenue = paid by id` does not hold for 2 groups\n    id 3: revenue: 50"), ("see", "select count(*) from mart.daily", [[1]]),
      ("load", rows("payments", (4, 4, "2026-03-04", 50, "2026-03-09"))), ("refresh", None), ("see", "select count(*) from mart.daily", [[2]]))
story("a rule that waits, by a column that is called like its last day", PAID.replace("RULE", "revenue = paid by id after 5 days 'finance counts the same money'").replace("{ id int", "{ last__order int").replace("one id", "one last__order").replace("{ id =", "{ last__order =").replace("by id", "by last__order"),
      ("load", MONEY.replace("(id ", "(last__order ") + rows("orders", (1, "2026-03-01", 50, "2026-03-01"), (2, "2026-03-20", 50, "2026-03-20"))),
      ("stops", "finance counts the same money: `revenue = paid by last__order` does not hold for 1 group\n    last__order 1: revenue: 50"))
TWO = """days in 'UTC'
source raw.a { shop int  no int  x int  w int  stamp time  arrives by stamp }
source raw.b { shop int  no int  x int  w int  stamp time  arrives by stamp }
each a is one shop, no in raw.a latest by stamp
each b is one shop, no in raw.b latest by stamp
each both is one (a, b) where a.x = b.x { measure n = count() }
table mart.p = n by a.w as aw, b.w as bw"""
AB = "".join(table(t, shop="int", no="int", x="int", w="int", stamp="time") for t in "ab") + rows("a", (1, 1, 7, 2, "2026-03-01"), (1, 2, 7, 3, "2026-03-01")) + rows("b", (1, 1, 8, 5, "2026-03-01"), (1, 2, 7, 11, "2026-03-01"))
story("a pair of two things whose keys have one name", TWO, ("refused", "one-definition"))
story("a pair of two things whose keys have one name, half of it said", TWO.replace("where a.x", "where b.shop = a.shop and a.x"), ("refused", "one-definition"))
story("a pair of two things that share their key", TWO.replace("a.x = b.x", "a.shop = b.shop and b.no = a.no"), ("load", AB), ("refresh", None), ("see", "select aw, bw, n from mart.p order by 1", [[2, 5, 1], [3, 11, 1]]),
      ("load", rows("b", (1, 1, 8, 6, "2026-03-02"))), ("refresh", None), ("see", "select aw, bw, n from mart.p order by 1", [[2, 6, 1], [3, 11, 1]]))
story("the days of a thing that has a day in its key", """days in 'UTC'
source raw.rates { currency text  day date  until date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each rate_day is one (rate, day) where day between rate.day and rate.until { measure days = count() }
table mart.t = days by day""", ("refused", "one-definition"))
story("a refund goes the other way", """days in 'UTC'
source raw.pairs { payer int  payee int  stamp time  arrives by stamp }
source raw.refunds { no int  payer int  payee int  amount decimal [EUR]  stamp time  arrives by stamp }
each pair is one payer, payee in raw.pairs latest by stamp { back = sum(refund.amount) }
each refund is one no in raw.refunds latest by stamp { -> pair(payee, payer) }
table mart.back = payer, payee, back of each pair""",
      ("load", table("pairs", payer="int", payee="int", stamp="time") + table("refunds", no="int", payer="int", payee="int", amount="dec", stamp="time")
       + rows("pairs", (1, 2, "2026-03-01"), (2, 1, "2026-03-01"), (1, 3, "2026-03-01"), (3, 1, "2026-03-01")) + rows("refunds", (1, 2, 1, 10, "2026-03-01"))), ("refresh", None),
      ("load", rows("refunds", (2, 3, 1, 5, "2026-03-02"))), ("refresh", None),
      ("see", "select payer, payee, cast(back as int) from mart.back order by payer, payee", [[1, 2, 10], [1, 3, 5], [2, 1, 0], [3, 1, 0]]))
story("a rule about months with some room", PAID.replace("RULE", "revenue = paid by month within 2 %").replace("time day", "time day").replace("source raw.orders", "days in 'UTC'\nsource raw.orders"),
      ("load", MONEY + rows("orders", (1, "2026-03-01", 1000, "2026-03-01")) + rows("payments", (1, 1, "2026-03-02", 981, "2026-03-02"))), ("refresh", None),
      ("load", rows("orders", (2, "2026-03-03", 10, "2026-03-03"))), ("stops", "`revenue = paid by month within 2 %` does not hold for 1 group"),
      ("accept", "accepted: `revenue = paid by month within 2 %`"), ("see", "select count(*) from mart.daily", [[2]]))
story("a rule that can never fail", PAID.replace("RULE", "revenue = revenue by day"), ("refused", "made-up"))
story("a rule between euros and pieces", PAID.replace("RULE", "revenue = orders by day").replace("measure revenue", "measure orders = count()  measure revenue"), ("refused", "unit"))
story("what waits breaks no rule about numbers", """
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
source raw.bills { id int  day date  currency text  amount decimal [currency]  booked decimal [EUR]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each bill is one id in raw.bills latest by stamp { -> rate or wait  time day  measure m = sum(amount * rate.rate)  measure booked = sum(booked) }
table mart.t = m, waiting(m) as waiting by day
require m = booked by day within 1 'the books say the same'""",
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", currency="text", amount="dec", booked="dec", stamp="time")
       + rows("rates", ("USD", "2026-03-01", 2, "2026-03-01")) + rows("bills", (1, "2026-03-01", "USD", 10, 20, "2026-03-01"), (2, "2026-03-02", "USD", 10, 20, "2026-03-02"))), ("refresh", None),
      ("load", rows("bills", (3, "2026-03-06", "USD", 10, 20, "2026-03-06"))), ("refresh", "note: 1 bill waits for its rate longer than 3 days, the first since 2026-03-02"),
      ("load", rows("rates", ("USD", "2026-03-02", 2.15, "2026-03-06"), ("USD", "2026-03-06", 2, "2026-03-06"))), ("stops", "the books say the same"))
story("somebody is ready to wait longer", """
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
source raw.bills { id int  day date  currency text  amount decimal [currency]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each bill is one id in raw.bills latest by stamp { -> rate or wait up to 10 days  time day  measure m = sum(amount * rate.rate) }
table mart.t = m, waiting(m) as waiting by day""",
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", currency="text", amount="dec", stamp="time")
       + rows("rates", ("USD", "2026-03-01", 2, "2026-03-01")) + rows("bills", (1, "2026-03-01", "USD", 10, "2026-03-01"), (2, "2026-03-02", "USD", 10, "2026-03-02"))), ("refresh", None),
      ("load", rows("bills", (3, "2026-03-09", "USD", 10, "2026-03-09"))), ("silent", "waits for its rate"),
      ("load", rows("bills", (4, "2026-03-13", "USD", 10, "2026-03-13"))), ("refresh", "note: 1 bill waits for its rate longer than 10 days, the first since 2026-03-02"))
MONTHS = """
days in 'UTC'
source raw.orders { id int  day date  team text  amount decimal [EUR]  stamp time  arrives by stamp }
each order is one id in raw.orders latest by stamp { time day  measure revenue = sum(amount)  measure orders = count()  measure mean = avg(amount) }
table mart.daily = revenue, orders by day, team
table mart.monthly = revenue, mean by month CLOSES"""
OLD_MONTHS = table("orders", id="int", day="date", team="text", amount="dec", stamp="time") + rows("orders", *[(n, f"2026-0{1 + n % 3}-1{n % 7}", "ab"[n % 2], 100, "2026-03-20") for n in range(300)])
story("a month that was over moves", MONTHS.replace("CLOSES", ""),
      ("load", OLD_MONTHS), ("refresh", None), ("load", rows("orders", (0, "2026-01-10", "a", 150, "2026-03-21"))), ("refresh", None), ("see", "select cast(revenue as int) from mart.monthly where month = '2026-01-01'", [[10050]]),
      ("load", rows("orders", (3, "2026-01-10", "b", 900, "2026-03-22"))), ("stops", "mart.daily moves in a month that was over\n    revenue from 2026-01-01: 10050 becomes 10850 (+8.0 %)"),
      ("see", "select cast(revenue as int) from mart.monthly where month = '2026-01-01'", [[10050]]),
      ("accept", "accepted: mart.daily"), ("see", "select cast(revenue as int) from mart.monthly where month = '2026-01-01'", [[10850]]),
      ("load", rows("orders", (1, "2026-02-11", "b", 900, "2026-03-23"))), ("refresh", None))
story("a table says itself when its months are over", MONTHS.replace("CLOSES", "closes after 5 days moves up to 0.1 %"),
      ("load", OLD_MONTHS), ("refresh", None), ("load", rows("orders", (1, "2026-02-11", "b", 150, "2026-03-21"))), ("stops", "mart.monthly moves in a month that was over\n    revenue from 2026-02-01: 10000 becomes 10050 (+0.5 %)"))
story("a month that is over loses everything", MONTHS.replace("CLOSES", "").replace("latest by stamp {", "latest by stamp { counts when day != 2026-01-10"),
      ("load", OLD_MONTHS), ("refresh", None), ("load", rows("orders", *[(n, "2026-01-10", "ab"[n % 2], 100, "2026-03-21") for n in range(0, 300, 3)])), ("stops", "becomes 0 (-100.0 %)"))
RIVALS = """
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
source raw.bills { id int  day date  shop text  currency text  amount decimal [currency]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each bill is one id in raw.bills latest by stamp { -> rate or wait  time day  measure m = sum(amount * rate.rate) }
table mart.t = m, PLACE waiting(m) as waiting by day, shop"""
story("who is first while a rival waits?", RIVALS.replace("PLACE", "rank(m) per day as place,"), ("refused", "gap"))
story("a share while others wait", RIVALS.replace("PLACE", "complete(m / (m per day)) as share,"), ("refused", "gap"))
story("a running total over days that wait", RIVALS.replace("PLACE", "running(m) per month as so_far,"), ("refused", "gap"))
story("the place says how many of its rivals wait", RIVALS.replace("PLACE", "rank(m) per day as place, waiting(m) per day as others,"),
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", shop="text", currency="text", amount="dec", stamp="time")
       + rows("rates", ("USD", "2026-03-01", 2, "2026-03-01")) + rows("bills", (1, "2026-03-01", "a", "USD", 10, "2026-03-01"), (2, "2026-03-01", "b", "GBP", 90, "2026-03-01"))), ("refresh", None),
      ("see", "select shop, place, others from mart.t order by shop", [["a", 1, 1], ["b", 2, 1]]))
story("nobody has a place until all are known", RIVALS.replace("PLACE", "rank(complete(m)) per day as place, complete(m) / (complete(m) per day) as share, trailing(complete(m), 2) as two,"),
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", shop="text", currency="text", amount="dec", stamp="time")
       + rows("rates", ("USD", "2026-03-01", 2, "2026-03-01"), ("USD", "2026-03-02", 2, "2026-03-01")) + rows("bills", (1, "2026-03-01", "a", "USD", 10, "2026-03-01"), (2, "2026-03-01", "b", "GBP", 30, "2026-03-01"),
        (3, "2026-03-02", "b", "USD", 10, "2026-03-01"))), ("refresh", None),
      ("see", "select day, shop, place, round(share * 100) + 0e0 as share, two + 0e0 as two from mart.t order by day, shop", [["2026-03-01", "a", None, None, 20], ["2026-03-01", "b", None, None, None], ["2026-03-02", "b", 1, 100, None]]),
      ("load", rows("rates", ("GBP", "2026-03-01", 2, "2026-03-02"))), ("refresh", None),
      ("see", "select day, shop, place, round(share * 100) + 0e0 as share, two + 0e0 as two from mart.t order by day, shop", [["2026-03-01", "a", 2, 25, 20], ["2026-03-01", "b", 1, 75, 60], ["2026-03-02", "b", 1, 100, 80]]))

# a thing that is known by something else than its number
PLACES = """
source raw.places { id int  user_id int  run_id int  opened_on date  stamp time  arrives by stamp }
source raw.users  { user_id int  stamp time  arrives by stamp }
each user  is one user_id in raw.users
each place is one id in raw.places latest by stamp { -> user or missing  time opened_on  measure places = count() }
table mart.t = places by day"""
def places(*some): return rows("places", *[(i, u, r, f"2026-0{1 + d // 28}-{1 + d % 28:02}", f"2026-0{1 + d // 28}-{1 + d % 28:02} 08:00:00") for i, u, r, d in some])
FIRST_PLACES = table("places", id="int", user_id="int", run_id="int", opened_on="date", stamp="time") + table("users", user_id="int", stamp="time") + rows("users", *[(u, "2026-01-01") for u in range(12)])
MANY_PLACES = [(i, i % 12, i // 12, i % 40) for i in range(120)]
story("the same one comes again under a new number", PLACES, ("load", FIRST_PLACES + places(*MANY_PLACES)), ("refresh", None), ("silent", "user_id"),
      ("load", places((500, 3, 4, 41))), ("refresh", "note: raw.places: so far there was one place for each `user_id, run_id`, and now there are more: is it the same one under a new `id`?"),
      ("load", places((501, 3, 5, 42))), ("refresh", None), ("silent", "so far there was one"),
      # another version of a known one is no other one
      ("load", places((7, 7, 0, 43))), ("refresh", None), ("silent", "so far there was one"))
story("two of them are alike from the beginning", PLACES, ("load", FIRST_PLACES + places(*MANY_PLACES, (500, 3, 4, 39))), ("refresh", "note: raw.places: almost every place has a `user_id, run_id` of its own, and some share one: are they the same one under two `id`?"))
story("many of them are alike, and that is how it is", PLACES, ("load", FIRST_PLACES + places(*MANY_PLACES, *[(500 + i, i % 12, i // 12, 39) for i in range(20)])), ("refresh", None), ("silent", "share one"))

SPELLED = """
source raw.codes  { code text  title text  stamp time  arrives by stamp }
source raw.visits { id int  day date  code text  stamp time  arrives by stamp }
each code  is one code in raw.codes latest by stamp
each visit is one id in raw.visits { -> code LINK  time day  title = code.title else '?'  measure visits = count() }
table mart.t = visits by title"""
CODES = table("codes", code="text", title="text", stamp="time") + table("visits", id="int", day="date", code="text", stamp="time") + rows("codes", ("E11", "a", "2026-01-01"), ("J45", "b", "2026-01-01"), ("K7", "c", "2026-01-01"))
def visits(*some): return rows("visits", *[(i, "2026-01-02", c, f"2026-01-0{d} 08:00:00") for i, c, d in some])
story("a key that is written in another way finds nobody", SPELLED.replace("LINK", "or missing"), ("load", CODES + visits((1, "E11", 2), (2, "X9", 2))), ("refresh", None), ("silent", "written almost the same"),
      ("load", visits((3, "e1.1 ", 3), (4, "0J45", 3), (5, "e1.1 ", 3), (6, "K7", 3))), ("refresh", "note: a visit finds no code, although one is there that is written almost the same\n    row_count 2 · there_is E11 · written e1.1 \n    row_count 1 · there_is J45 · written 0J45"),
      ("load", visits((7, "J45", 4))), ("refresh", None), ("silent", "written almost the same"))
story("one key is written in two ways", SPELLED.replace("LINK", "or missing"), ("load", CODES + visits((1, "E11", 2))), ("refresh", None), ("silent", "written in two ways"),
      ("load", rows("codes", ("e11", "a", "2026-01-03"))), ("refresh", "note: raw.codes.code is written in two ways, and each of them is a code of its own"),
      ("load", rows("codes", ("e11", "z", "2026-01-04"))), ("refresh", None), ("silent", "written in two ways"))

# a server that speaks a language sorts `a` before `B`
story("texts go by their bytes", """
source raw.people { id int  name text  team text  stamp time  arrives by stamp }
each person is one id in raw.people latest by stamp {
  early = name < 'b'  middle = name between 'B' and 'a'  first = least(name, 'b')
  head = min(name) per team  place = row(id) per team by name  after = next(name) per team by name desc
  measure lowest = min(name)  measure highest = max(name)
}
source raw.sizes { id int  version text  size int  stamp time  arrives by stamp }
each build is one id, version in raw.sizes latest by stamp { measure size_now = sum(size) at last version per id }
table mart.people = id, early, middle, first, head, place, after of each person
table mart.teams = lowest, highest by person.team having lowest < 'a'
table mart.sizes = size_now by build.id""",
      ("load", table("sizes", id="int", version="text", size="int", stamp="time") + rows("sizes", (1, "a", 10, "2026-03-01"), (1, "B", 20, "2026-03-01")) + table("people", id="int", name="text", team="text", stamp="time") + rows("people", (1, "a_b", "x", "2026-03-01"), (2, "B", "x", "2026-03-01"), (3, "Ž", "y", "2026-03-01"), (4, "z", "y", "2026-03-01"))), ("refresh", None),
      ("see", "select id, early, middle, first, head, place, after from mart.people order by id", [[1, True, False, "a_b", "B", 2, "B"], [2, True, True, "B", "B", 1, None], [3, False, False, "b", "z", 2, "z"], [4, False, False, "b", "z", 1, None]]),
      ("see", "select team, lowest, highest from mart.teams", [["x", "B", "a_b"]]), ("see", "select id, size_now from mart.sizes", [[1, 10]]))

PATTERNS = r"""
source raw.codes { id int  code text  stamp time  arrives by stamp }
each code is one id in raw.codes latest by stamp { one = code like 'a_b'  line = code like 'a\_b'  slash = code like '%\\%'  whole = code not like '%\%'  own = 'a%' like code }
table mart.codes = id, one, line, slash, whole, own of each code"""
def written(sql): return sql.replace("\\\\", "\\") if engine == "duck" else sql  # it has no signs behind a backslash
story("a pattern and the signs themselves", PATTERNS, ("load", written(table("codes", id="int", code="text", stamp="time") + rows("codes", *[(i, c, "2026-03-01") for i, c in enumerate(["axb", "a_b", "a\\_b", "a\\b", "50%", "a\\%"])]))), ("refresh", None),
      ("see", "select id, one, line, slash, whole, own from mart.codes order by id", [[0, True, False, False, True, False], [1, True, True, False, True, False], [2, False, False, True, True, False], [3, True, False, True, True, False], [4, False, False, False, False, False], [5, False, False, True, False, True]]))
story("a backslash in a pattern before any other sign", PATTERNS.replace(r"a\_b", r"a\xb"), ("says", "check", "in a pattern a backslash stands before `%`, `_` or another backslash"))

story("the first run comes before the first row", RIVALS.replace("PLACE ", ""),
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("bills", id="int", day="date", shop="text", currency="text", amount="dec", stamp="time")), ("refresh", None), ("see", "select count(*) from mart.t", [[0]]),
      ("load", rows("bills", (1, "2026-03-01", "x", "USD", 10, "2026-03-01"))), ("refresh", None), ("see", "select waiting from mart.t", [[1]]),
      ("load", rows("rates", ("USD", "2026-03-01", 2, "2026-03-02"))), ("refresh", None), ("see", "select waiting from mart.t", [[0]]))

# columns that are called like something the checks say themselves: ClickHouse takes `version` for the new name, DuckDB `partner` for the old one
BUILDS = """
source raw.sizes { id int  version text  size int  stamp time  arrives by stamp }
each build is one id, version in raw.sizes latest by stamp { measure size_now = sum(size) }
table mart.sizes = size_now by build.id, build.version"""
SIZES = table("sizes", id="int", version="text", size="int", stamp="time") + rows("sizes", (1, "a", 10, "2026-03-01"), (1, "b", 20, "2026-03-01"))
story("two latest rows, and a key that is called version", BUILDS, ("load", SIZES), ("refresh", None), ("see", "select id, version, size_now from mart.sizes order by version", [[1, "a", 10], [1, "b", 20]]),
      ("load", rows("sizes", (1, "a", 30, "2026-03-01"))), ("stops", ("two different rows of raw.sizes claim to be the latest of one build", "id 1 · row_count 2 · version a · version__ 2026-03-01")))
story("two latest rows that differ in their version", BUILDS.replace("one id, version", "one id").replace(" by build.id, build.version", " by build.id"),
      ("load", table("sizes", id="int", version="text", size="int", stamp="time") + rows("sizes", (1, "a", 10, "2026-03-01"), (1, "b", 10, "2026-03-01"))), ("stops", "two different rows of raw.sizes claim to be the latest of one build"))
SHIPMENTS = """
source raw.ports     { port text  stamp time  arrives by stamp }
source raw.shipments { partner text  fine int  port text  boxes int  stamp time  arrives by stamp }
each port     is one port in raw.ports
each shipment is one partner, fine in raw.shipments { -> port  require boxes > 0 'a shipment has boxes'  measure sent = sum(boxes) }
table mart.sent = sent by shipment.partner"""
PORTS = table("ports", port="text", stamp="time") + rows("ports", ("Oslo", "2026-03-01")) + table("shipments", partner="text", fine="int", port="text", boxes="int", stamp="time") + rows("shipments", ("a", 1, "Oslo", 5, "2026-03-01"))
story("a link that finds nobody, and a key that is called partner", SHIPMENTS, ("load", PORTS), ("refresh", None), ("load", rows("shipments", ("a", 2, "Rome", 5, "2026-03-02"))), ("stops", "a shipment without its port"))
story("a rule that is broken, and a key that is called fine", SHIPMENTS, ("load", PORTS), ("refresh", None), ("load", rows("shipments", ("a", 2, "Oslo", 0, "2026-03-02"))), ("stops", "a shipment has boxes"))
story("a key with the name of the newest row", BUILDS.replace("version", "newest"), ("load", SIZES.replace("version", "newest")), ("refresh", None), ("see", "select id, newest, size_now from mart.sizes order by newest", [[1, "a", 10], [1, "b", 20]]))
story("the number of a cheque", """
source raw.cheques { check_no int  amount int  stamp time  arrives by stamp }
each cheque is one check_no in raw.cheques { measure paid = sum(amount) }
table mart.cheques = paid by check_no""", ("load", table("cheques", check_no="int", amount="int", stamp="time") + rows("cheques", (7, 10, "2026-03-01"), (7, 20, "2026-03-01"))), ("stops", ("raw.cheques has several rows for one cheque", "check_no 7 · row_count 2")))
story("a table without groups, and a number that is called one", BUILDS.replace(" by build.id, build.version", " as one"), ("load", SIZES), ("refresh", None), ("see", "select one from mart.sizes", [[30]]),
      ("load", rows("sizes", (2, "a", 5, "2026-03-02"))), ("refresh", None), ("see", "select one from mart.sizes", [[35]]))
# ---------------------------------------------------------------- two values and one name
PEOPLE = """
source raw.regions   { id int  name kind in ('north', 'south')  stamp time  arrives by stamp }
source raw.customers { id int  k_id int  region_id int  region__name kind in ('old', 'new')  since_day date  stamp time  arrives by stamp }
source raw.orders    { id int  customer_id int  amount int  day date  n0 int  stamp time  arrives by stamp }
each region   is one id in raw.regions latest by stamp
each customer is one id in raw.customers latest by stamp { -> region(region_id) }
each order    is one id in raw.orders latest by stamp { time day  -> customer(customer_id)
  first_here = row() per customer.region.name by id = 1  first_there = row() per customer.region__name by id = 1  measure total = sum(amount) }
each open_day is one (customer, day) where customer.region.name = 'north' and customer.region__name = 'old' and day between customer.since_day and customer.since_day + 1 { measure days = count() }
"""
SOME = (table("regions", id="int", name="text", stamp="time") + rows("regions", (1, "north", "2026-03-01"))
        + table("customers", id="int", k_id="int", region_id="int", region__name="text", since_day="date", stamp="time") + rows("customers", (1, 7, 1, "old", "2026-03-01", "2026-03-01"), (2, 8, 1, "new", "2026-03-01", "2026-03-01"))
        + table("orders", id="int", customer_id="int", amount="int", day="date", n0="int", stamp="time") + rows("orders", (1, 1, 10, "2026-03-01", 4, "2026-03-01"), (2, 2, 20, "2026-03-02", 4, "2026-03-02")))
story("a column that is called like the key of a link", PEOPLE + "table mart.t = total by order.customer.k_id as k", ("load", SOME), ("refresh", None), ("see", "select k, total from mart.t order by k", [[7, 10], [8, 20]]))
story("a column that is called like a value behind a link", PEOPLE + """
table mart.t = total by order.customer.region.name as a, order.customer.region__name as b
table mart.u = total by order.customer.region__name as b, order.customer.region.name as a""", ("load", SOME), ("refresh", None),
      ("see", "select a, b, total from mart.t order by b", [["north", "new", 20], ["north", "old", 10]]), ("see", "select a, b, total from mart.u order by b", [["north", "new", 20], ["north", "old", 10]]))
story("places among siblings of two sorts with one name", PEOPLE + "table mart.t = total by order.first_here, order.first_there", ("load", SOME), ("refresh", None),
      ("see", "select first_here, first_there, total from mart.t order by total", [[True, True, 10], [False, True, 20]]))
story("the side of a pair has two values with one name", PEOPLE + "table mart.t = days by day", ("load", SOME), ("refresh", None), ("see", "select day, days from mart.t order by day", [["2026-03-01", 1], ["2026-03-02", 1]]))
story("a running total by a column that is called n0", PEOPLE + "table mart.t = total, running(total) per all as so_far by order.n0, day", ("load", SOME), ("refresh", None),
      ("see", "select n0, day, total, so_far from mart.t order by day", [[4, "2026-03-01", 10, 10], [4, "2026-03-02", 20, 30]]))
story("numbers of two things by names of the compiler", """
source raw.orders { id int  m0 int  d1 int  here int  amount int  stamp time  arrives by stamp }
source raw.visits { id int  m0 int  d1 int  here int  stamp time  arrives by stamp }
each order is one id in raw.orders latest by stamp { measure revenue = sum(amount) }
each visit is one id in raw.visits latest by stamp { measure visits = count() }
table mart.t = revenue, visits by d1, m0, here""", ("load", table("orders", id="int", m0="int", d1="int", here="int", amount="int", stamp="time") + rows("orders", (1, 4, 8, 0, 10, "2026-03-01"), (2, 4, 8, 0, 20, "2026-03-02"))
      + table("visits", id="int", m0="int", d1="int", here="int", stamp="time") + rows("visits", (1, 4, 8, 0, "2026-03-01"))), ("refresh", None), ("see", "select d1, m0, here, revenue, visits from mart.t", [[8, 4, 0, 30, 1]]))
story("a key that is called like the first value of its row", """
source raw.bills    { v0 int  size int  sent date  stamp time  arrives by stamp }
source raw.payments { id int  bill_id int  paid_on date  stamp time  arrives by stamp }
each payment is one id in raw.payments latest by stamp { -> bill(bill_id) }
each bill    is one v0 in raw.bills latest by stamp { time sent  last_paid = max(payment.paid_on)  measure late = count() where last_paid is not null and last_paid > sent }
table mart.t = late by bill.size + 1 as next_size""", ("load", table("bills", v0="int", size="int", sent="date", stamp="time") + rows("bills", (1, 1, "2026-03-01", "2026-03-01"), (2, 1, "2026-03-01", "2026-03-01"))
      + table("payments", id="int", bill_id="int", paid_on="date", stamp="time") + rows("payments", (1, 2, "2026-03-05", "2026-03-05"))), ("refresh", None), ("see", "select next_size, late from mart.t", [[2, 1]]))
story("the last level by a column that is called v", """
source raw.stock { item int  v int  day date  pieces int at day  stamp time  arrives by stamp }
each stock is one item, day in raw.stock latest by stamp { time day  measure in_stock = sum(pieces) at last day per item }
table mart.t = in_stock by stock.v""", ("load", table("stock", item="int", v="int", day="date", pieces="int", stamp="time")
      + rows("stock", (1, 3, "2026-03-01", 10, "2026-03-01"), (1, 3, "2026-03-02", 12, "2026-03-02"), (2, 3, "2026-03-02", 100, "2026-03-02"))), ("refresh", None), ("see", "select v, in_stock from mart.t", [[3, 112]]))
MOVES = """days in 'UTC'
source raw.sales { id int  shop text  day date  paid int  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { time day  fee = paid * 2  measure total = sum(paid) }
table mart.monthly = total by month closes after 5 days moves up to 2 %
table mart.rows = id, paid, fee of each sale"""
story("a run that is stopped has written nothing", [MOVES, MOVES.replace("= total by", "= total as revenue by").replace("fee = paid", "price = paid").replace("paid, fee of", "paid, price of")],
      ("load", table("sales", id="int", shop="text", day="date", paid="int", stamp="time") + rows("sales", (1, "a", "2026-01-10", 100, "2026-03-01"), (2, "b", "2026-03-01", 20, "2026-03-01"))), ("refresh", None),
      ("load", rows("sales", (3, "a", "2026-01-11", 900, "2026-03-20"))), ("program", 1), ("stops", ("revenue from 2026-01-01: 100 becomes 1000", "nothing was written")),
      ("see", "select month, total from mart.monthly order by month", [["2026-01-01", 100], ["2026-03-01", 20]]), ("see", "select id, paid, fee from mart.rows order by id", [[1, 100, 200], [2, 20, 40]]),
      ("accept", "computed 1"), ("silent", "did not finish"), ("see", "select id, paid, price from mart.rows order by id", [[1, 100, 200], [2, 20, 40], [3, 900, 1800]]),
      ("see", "select month, revenue from mart.monthly order by month", [["2026-01-01", 1000], ["2026-03-01", 20]]))
PAID = """source raw.sales { id int  paid int  was_paid int  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { measure total = sum(paid)  measure was_total = sum(was_paid) }
table mart.s = total, was_total by sale.id"""
story("a number gets another name, beside one that is called like it was", [PAID, PAID.replace("= total,", "= total as fee,"), PAID.replace("= total, was_total", "= was_total as fee, total as was_total")],
      ("load", table("sales", id="int", paid="int", was_paid="int", stamp="time") + rows("sales", (1, 10, 5, "2026-03-01"), (2, 20, 7, "2026-03-02"))), ("refresh", None),
      ("program", 1), ("refresh", None), ("see", "select id, fee, was_total from mart.s order by id", [[1, 10, 5], [2, 20, 7]]),
      ("program", 2), ("refresh", None), ("see", "select id, fee, was_total from mart.s order by id", [[1, 5, 10], [2, 7, 20]]))
story("a source that does not say where it is", PAID.replace("raw.sales", "sales"), ("stops", "there is no table sales: its name has to say in which schema it is"))
story("two names that are one", BUILDS.replace("size int", "size int  Size int").replace("mart.sizes", "mart.new_sizes") + "\ntable mart_new.sizes = size_now by build.id\ntable mart.NEW_sizes = size_now by build.id",
      ("says", "check", "`Size` and `size` differ only in upper and lower case", "`mart_new.sizes` and `mart.new_sizes` would be stored under one name", "`mart.NEW_sizes` and `mart.new_sizes` differ only in upper and lower case"))
story("names that belong to the compiler", BUILDS.replace("size int", "size int  new__ int  _gone bool").replace("size_now by", "size_now as h__ by").replace("mart.sizes", "mart.sizes__new"),
      ("says", "check", "`new__`: names that end in two underscores", "`h__`: names that end in two underscores", "`mart.sizes__new`: names that end in `__` or `__new` belong to the compiler", "`_gone`: this name belongs to the compiler"))
# one of the databases loses the columns of the third table in a value that is called like one of the first two
story("values that are called like the joined tables", """
source raw.accounts { id int  tier text  stamp time  arrives by stamp }
source raw.items { id int  account_id int  stamp time  arrives by stamp }
source raw.lines { id int  day date  item_id int  amount decimal [EUR]  stamp time  arrives by stamp }
days in 'UTC'
each account is one id in raw.accounts latest by stamp
each item is one id in raw.items latest by stamp
each line is one id in raw.lines latest by stamp {
  -> item(item_id) or missing
  account_id = item.account_id
  -> account(account_id) or missing
  time day
  t = account.tier else 'none'
  l_item = lower(account.tier) else 'nobody'
  measure sold = sum(amount)
}
table mart.lines = id, t, l_item of each line
table mart.share = sold as g, sold / (sold per month) as t0, sold / (sold per t) as t1, previous(sold) as p1 by day, t""",
      ("load", table("accounts", id="int", tier="text", stamp="time") + table("items", id="int", account_id="int", stamp="time") + table("lines", id="int", day="date", item_id="int", amount="dec", stamp="time")
       + rows("accounts", (10, "Gold", "2026-03-01"), (11, "Basic", "2026-03-01")) + rows("items", (1, 10, "2026-03-01"), (2, 11, "2026-03-01"))
       + rows("lines", (1, "2026-03-01", 1, 5, "2026-03-01"), (2, "2026-03-02", 2, 7, "2026-03-02"), (3, "2026-03-02", 4, 9, "2026-03-02"), (4, "2026-04-01", 1, 3, "2026-04-01"), (5, "2026-04-02", 1, 2, "2026-04-02"))),
      ("refresh", None), ("see", "select id, t, l_item from mart.lines order by id", [[1, "Gold", "gold"], [2, "Basic", "basic"], [3, "none", "nobody"], [4, "Gold", "gold"], [5, "Gold", "gold"]]),
      ("see", "select t, g + 0e0 as g, round(t0 * 1000) + 0e0 as of_month, round(t1 * 1000) + 0e0 as of_tier, p1 + 0e0 as before from mart.share order by day, t",
       [["Gold", 5, 238, 500, 0], ["Basic", 7, 333, 1000, 0], ["none", 9, 429, 1000, 0], ["Gold", 3, 600, 300, 0], ["Gold", 2, 400, 200, 3]]),
      ("load", rows("accounts", (10, "Silver", "2026-04-03"), (12, "Free", "2026-04-03")) + rows("items", (4, 12, "2026-04-03"))), ("refresh", None),
      ("see", "select id, t, l_item from mart.lines order by id", [[1, "Silver", "silver"], [2, "Basic", "basic"], [3, "Free", "free"], [4, "Silver", "silver"], [5, "Silver", "silver"]]),
      ("see", "select t, g + 0e0 as g, round(t0 * 1000) + 0e0 as of_month, round(t1 * 1000) + 0e0 as of_tier, p1 + 0e0 as before from mart.share order by day, t",
       [["Silver", 5, 238, 500, 0], ["Basic", 7, 333, 1000, 0], ["Free", 9, 429, 1000, 0], ["Silver", 3, 600, 300, 0], ["Silver", 2, 400, 200, 3]]))

main()
