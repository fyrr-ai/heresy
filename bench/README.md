# Who notices?

The same three reports of a small shop in SQL, dbt and Heresy, and 20 mistakes.

```sh
python3 bench/run.py      # ten seconds; needs `sin`, `duckdb` and `dbt` (`pip install dbt`)
```

- Before a mistake is made, all three give the numbers that we computed by hand from [the data](shop/data.sql),
  and nothing complains.
- Then one mistake is made and everything is built again. It is caught if anything stops or complains. It got
  away if a report is wrong and nothing was said.
- SQL and dbt run [the same queries](shop/dbt/models). dbt also has its four built-in tests (`unique`,
  `not_null`, `accepted_values`, `relationships`) wherever they pass on the correct project: 43 tests for 9 models.
- [Heresy](shop/heresy/shop.each) has no tests and no extra rules.
- [The list](mistakes.py) was finished before the first run. Nothing was removed from it afterwards.
- dbt 1.12.8 and 2.0.20 catch the same six.

<!-- mistakes -->
| Mistake | SQL | dbt | Heresy |
| --- | --- | --- | --- |
| The order is counted once for every barrel | **got away** | **got away** | does not compile: this contains a value of `order`, and one `order` has many `barrel` |
| Dollars are added to euros | **got away** | **got away** | does not compile: nothing in this number can wait |
| The stock of every day is added up | **got away** | **got away** | does not compile: this is a level at a `day`, a sum over several days counts the same pieces again |
| Orders of unknown customers fail a condition in silence | **got away** | `not_null` | does not compile: `customer` may be missing here |
| The price is an average of averages | **got away** | **got away** | does not compile: the average of ratios is not the ratio of the whole |
| The average divides by orders whose money is not there yet | **got away** | **got away** | does not compile: `revenue` leaves out the rows that wait for their `rate`, `orders` counts them |
| Nobody says that a number is not finished | **got away** | **got away** | does not compile: `revenue` leaves out the rows that wait for their `rate`, and nobody would see it |
| The rate is looked up by currency, the day is forgotten | **got away** | `unique` | does not compile: one `rate` is found by (currency, day), this link gives 1 of 2 parts |
| An order counts again whenever its status changes | **got away** | `unique` | the script stops: raw.orders has several rows for one order |
| A missing rate becomes 0 | **got away** | **got away** | does not compile: nobody has measured this 0 |
| Orders of unknown customers are lost | **got away** | **got away** | the script stops: a order without its customer |
| Cancelled orders count | **got away** | **got away** | does not compile: which `order` count? `status` goes through 'paid', 'shipped', 'cancelled' |
| The filter looks for 'canceled', the source writes 'cancelled' | **got away** | **got away** | does not compile: 'canceled' is not one of the values of this column: paid, shipped, cancelled |
| The day ends in London, the shop is in Prague | **got away** | **got away** | does not compile: which day a moment belongs to depends on the zone |
| The amount is divided by the rate | **got away** | **got away** | does not compile: this adds amounts in different units: the currency in order.currency^2 / EUR |
| The shop invents the status 'returned' | **got away** | `accepted_values` | the script stops: raw.orders.status has a value that nobody has described |
| A customer is suddenly there twice | **got away** | `unique` | the script stops: raw.customers has several rows for one customer |
| The shop sends cents instead of euros | **got away** | **got away** | **got away** |
| The export of the orders breaks off | **got away** | `relationships` | the script stops: a barrel without its order |
| An order counts on the day of its last change | **got away** | **got away** | **got away** |

Tests written by hand would catch more, on both sides. There are none here.

## 100 real bug fixes

We picked the 20 mistakes ourselves, and we know our language. So we also took 100 bug fixes that we did not
pick, they are in [real.csv](real.csv). There are 2,316 commits of the last three years in 15 public dbt and SQL
projects whose message sounds like a bug fix. An AI that did not know what the list was for read them in random
order and kept the first 100 that repaired a number which people had already seen, at most 12 per project.

Two AI judges read every case without seeing each other's answers: what would have happened to this mistake in
Heresy? They could only answer `A`, "it cannot happen, or it is stopped without anybody having thought of it",
after they had shown it with a program that runs.

<!-- judges -->
| Caught | Both judges agree | At least one |
| --- | ---: | ---: |
| By Heresy, without a test | 23 | 42 |
| By dbt, if the project had every usual test | 22 | 35 |

A dbt test has to be there, and often it was not. Of these 35 mistakes, the tests in the project would have caught 15.
For 18 nobody had written the test. For 2 we cannot tell, because their test tolerates a few wrong rows.

Why is Heresy not far ahead of a project that has all the tests? Here is every mistake once, in the first row where at
least one judge puts it:

<!-- why -->
| | Of 100 |
| --- | ---: |
| Heresy catches it, and so does a usual dbt test: mostly duplicates | 28 |
| Only Heresy catches it, for example when rows arrive late | 14 |
| Only a usual dbt test catches it: an empty column, a second key, a wrong code | 7 |
| It is a business rule, for example whether an app store fee belongs to revenue | 30 |
| Heresy cannot express that part, it stays SQL | 9 |
| Heresy would catch it if somebody wrote one more sentence | 12 |

Among the 100 there is no mix of currencies, no average of averages and no summed stock level. We cannot tell whether
these are rare or whether nobody notices them.

The other answers in the file: `B` one more sentence in the program would stop it, `C` only a second source would
show it, `D` a business rule, `E` it is about running the program, `N` the language cannot express it.

## Speed

```sh
python3 bench/speed.py      # a few minutes; run it again for every version of dbt on the path
```

100 branches of the same shop: 900 models and 4,300 tests in dbt, 300 tables in Heresy. All of them read the same
small source tables. So the database has almost nothing to do, and what is measured is the tool. Seconds, the
median of three runs, on a laptop with an Intel i9-12900H, four threads for dbt:

<!-- speed -->
| | One line changed | Everything |
| --- | ---: | ---: |
| Heresy | 0.07 | 3.6 |
| dbt 2.0.20 | 2.7 | 15 |
| dbt 1.12.8 | 4.7 | 82 |

- One line changed is `sin check *.each` for Heresy and `dbt build --select int_orders_50+` for dbt: the changed model,
  the 2 that depend on it and their 14 tests.
- Everything is `sin deploy *.each | duckdb` and `dbt build`.
- `sin check` needs no data and finds 13 of the 20 mistakes above. The other 5 are found by the deploy script, so for
  them the second column counts.
- With large tables both builds take longer. The check does not.
