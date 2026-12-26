"""20 mistakes for one shop. The list was finished before the first run, and nothing was taken from it afterwards.

A mistake is the smallest edit that a tired author would make: once in the SQL, which dbt and plain SQL share, and once in Heresy.
Four of them are nobody's edit, there the source changes.
"""
STG, INT, DAILY, MONTHS, STOCK = "staging/stg_orders.sql", "intermediate/int_orders.sql", "marts/daily.sql", "marts/months.sql", "marts/stock.sql"
VOLUME = "with volume as (select order_id, sum(litres) as litres from {{ ref('stg_barrels') }} group by order_id)\n"

MISTAKES = [      # name, what happened, the edit in SQL, the edit in Heresy
 # the seven sins
 ("gluttony", "The order is counted once for every barrel",
  [(DAILY, VOLUME, ""), (DAILY, "join volume v", "join {{ ref('stg_barrels') }} v")],
  [("  measure revenue = sum(eur)\n", ""), ("  measure litres = sum(litres)\n", "  measure litres = sum(litres)\n  measure revenue = sum(order.eur)\n")]),
 ("lust", "Dollars are added to euros",
  [(INT, "o.amount * r.eur_per_unit as eur", "o.amount as eur")],
  [("amount * rate.eur_per_unit", "amount")]),
 ("greed", "The stock of every day is added up",
  [(STOCK, "arg_max(litres, day)", "sum(litres)")],
  [("sum(litres) at last day per goo", "sum(litres)")]),
 ("sloth", "Orders of unknown customers fail a condition in silence",
  [(INT, "coalesce(c.country, 'unknown')", "c.country")],
  [("customer.country else 'unknown'", "customer.country")]),
 ("wrath", "The price is an average of averages",
  [(MONTHS, "sum(o.eur) / sum(v.litres)", "avg(o.eur / v.litres)")],
  [("  measure revenue = sum(eur)\n", "  measure revenue = sum(eur)\n  volume  = sum(barrel.litres)\n  measure price = avg(eur / volume)\n"), ("measure price         = complete(revenue / litres)\n", "")]),
 ("envy", "The average divides by orders whose money is not there yet",
  [(MONTHS, "case when count(o.eur) = count(*) then sum(o.eur) / count(*) end", "sum(o.eur) / count(*)")],
  [("complete(revenue / orders)", "revenue / orders")]),
 ("pride", "Nobody says that a number is not finished",
  [(DAILY, "       count(*) filter (where o.eur is null) as waiting,\n", "")],
  [(" waiting(revenue) as waiting,", "")]),
 # the classics
 ("half a key", "The rate is looked up by currency, the day is forgotten",
  [(INT, " and r.day = o.day", "")],
  [("-> rate or wait", "-> rate(currency) or wait")]),
 ("every version", "An order counts again whenever its status changes",
  [(STG, "\nqualify row_number() over (partition by order_id order by updated_at desc) = 1", "")],
  [(" latest by updated_at", "")]),
 ("zero", "A missing rate becomes 0",
  [(INT, "o.amount * r.eur_per_unit", "o.amount * coalesce(r.eur_per_unit, 0)")],
  [("amount * rate.eur_per_unit", "amount * (rate.eur_per_unit else 0)")]),
 ("inner join", "Orders of unknown customers are lost",
  [(INT, "left join {{ ref('stg_customers') }}", "join {{ ref('stg_customers') }}")],
  [("-> customer or missing", "-> customer")]),
 ("no filter", "Cancelled orders count",
  [(INT, "\nwhere o.status <> 'cancelled'", "")],
  [("  counts when status in ('paid', 'shipped') not ('cancelled')\n", "")]),
 ("one l", "The filter looks for 'canceled', the source writes 'cancelled'",
  [(INT, "<> 'cancelled'", "<> 'canceled'")],
  [("not ('cancelled')", "not ('canceled')")]),
 ("time zone", "The day ends in London, the shop is in Prague",
  [(STG, "(ordered_at at time zone 'UTC' at time zone 'Europe/Prague')::date", "ordered_at::date")],
  [("days in 'Europe/Prague'\n", "")]),
 ("upside down", "The amount is divided by the rate",
  [(INT, "o.amount * r.eur_per_unit", "o.amount / r.eur_per_unit")],
  [("amount * rate.eur_per_unit", "amount / rate.eur_per_unit")]),
 # the source changes
 ("new status", "The shop invents the status 'returned'",
  "insert into raw.orders values (9, 1, '2026-11-03 10:00', 'EUR', 300, 'returned', '2026-11-03 15:00'); insert into raw.barrels values (9, 1, 'slime', 300);", None),
 ("twins", "A customer is suddenly there twice",
  "insert into raw.customers values (1, 'DE');", None),
 ("cents", "The shop sends cents instead of euros",
  "insert into raw.orders values (9, 1, '2026-11-03 10:00', 'EUR', 10000, 'paid', '2026-11-03 10:00'); insert into raw.barrels values (9, 1, 'slime', 100);", None),
 ("half a file", "The export of the orders breaks off",
  "delete from raw.orders where order_id = 8;", None),
 # nobody can know
 ("wrong day", "An order counts on the day of its last change",
  [(STG, "(ordered_at at", "(updated_at at")],
  [("day(ordered_at)", "day(updated_at)")]),
]
