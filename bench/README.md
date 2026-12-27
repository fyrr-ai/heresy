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

We picked the 20 mistakes ourselves, and we know our language. So we also took bug fixes that we did not pick, they
are in [real.csv](real.csv). There are 2,316 commits of the last three years in 15 public dbt and SQL projects whose
message sounds like a bug fix. An AI that did not know what the list was for read them in random order and kept those
that repaired a number which people had already seen, up to 100 fixes and at most 12 per project.

We did this twice. The first hundred gave 23 to 42. Then we used them to improve the compiler, so they say nothing
about it any more. The second hundred is new: nobody who worked on the compiler had read a case before it was finished,
we only knew how many of each kind there were. All numbers here come from the second hundred. Since then we repaired
14 faults in the compiler, and it refuses a few more names. About the 158 programs that the judges wrote, `sin check`
still says the same.

Two AI judges read every case without seeing each other's answers: what would have happened to this mistake in
Heresy? They could only answer `A`, "it cannot happen, or it is stopped without anybody having thought of it",
after they had shown it with a program that runs.

<!-- judges -->
| Caught | Both judges agree | At least one |
| --- | ---: | ---: |
| By Heresy, without a test | 34 | 45 |
| By dbt, if the project had every usual test | 18 | 21 |

A dbt test has to be there, and often it was not. Of these 21 mistakes, the tests in the project would have caught 7.
For 13 nobody had written the test. For 1 we cannot tell.

Six of the 34 are not refused. Heresy prints that something looks odd in the new table, for example that a condition
meets no row, and somebody has to read it.

Here is every mistake once, in the first row where at least one judge puts it:

<!-- why -->
| | Of 100 |
| --- | ---: |
| Heresy catches it, and so does a usual dbt test: mostly duplicates | 20 |
| Only Heresy catches it: a missing value, half of a key, a condition that never matches | 25 |
| Only a usual dbt test catches it | 1 |
| Heresy wants to know the reason, but a wrong reason gets through | 12 |
| It is a business rule, for example whether a revealed answer counts as an attempt | 32 |
| Heresy cannot express that part, it stays SQL | 4 |
| Only one more sentence in the program or a second source would show it | 6 |

Among the 100 there is one amount in the wrong currency, no average of averages and no summed stock level. We cannot
tell whether these are rare or whether nobody notices them.

The other answers in the file: `S` Heresy stops until somebody has written a reason, `B` one more
sentence in the program would stop it, `C` only a second source would show it, `D` a business rule, `E` it is about
running the program, `N` the language cannot express it.

## 144 new reports

Catching old mistakes does not prove that agents make fewer new ones. So we turned 24 of these fixes into orders for a
new report. An order is a request, a description of the raw tables, and rows in which the old mistake changes the
numbers. It does not say where the trap is.

Two AI models wrote every report three times, in separate sessions: in dbt, in dbt with
[a page of 13 questions](questions.md), and in Heresy, which they had never seen. The questions are the ones that Heresy
asks. A report is wrong if it is wrong where the old mistake was. All results are in [reports.csv](reports.csv).

<!-- reports -->
| Wrong, and nothing complained | dbt | dbt and 13 questions | Heresy |
| --- | ---: | ---: | ---: |
| GPT-6 Luna, 24 reports | 12 | 7 | 7 |
| Gemini 4 Hydrogen, 24 reports | 4 | 4 | 5 |
| Together, 48 reports | 16 | 11 | 12 |
| Both models, and a machine compares their tables, 24 pairs | 2 | 3 | 4 |

- Before the first report we wrote down when we may say that Heresy prevents mistakes which dbt lets through: if at
  least 15 of 100 fewer reports are wrong, and neither model gets worse. It was 8 of 100, and one model got worse. So
  we do not say it.
- From dbt to Heresy 6 reports got better and 2 got worse. If both were equally good, a difference this large would
  still come up in 29 of 100 trials.
- The questions helped as much as the language, and any tool can ask them.
- Luna gained from the questions and from the language. Hydrogen gained from neither.
- The best result needs no new language: both models write the report in dbt, and a machine compares the two tables. If
  they are equal, the report goes live, otherwise a person decides. We only counted this after we knew the other rows.
- 44 of the 48 programs in Heresy contain a piece of plain SQL, and there the compiler sees less.
- New reports from a complete request are easier than a project that has grown for years. We have not tested that.

## Two authors

The compiler cannot see that a program says something else than you meant. We tried whether a second author can.

- Two AI models invented two companies, one with charging stations and one with hotels. For each they wrote 12 requests
  that are easy to misread, and the right programs.
- Five other models wrote the same 24 changes: GPT-6 Luna, Gemini 4 Hydrogen, Gemini Helium, Claude Haiku 5.5 and GPT-6.2 Sol.
  They got the request, the program before, a page about the language and the names of the new columns. Nobody saw the work
  of another one.
- `sin same` compared every program with the right one and with those of the other four. All pairs are in
  [authors.csv](authors.csv).

<!-- authors -->
| | Comparisons | Noticed |
| --- | ---: | ---: |
| One of the 9 wrong programs with the other four | 36 | 30 |
| One of the 111 right programs with the other four, so in vain | 444 | 30 |

- The 6 that got through belong to one request. It does not say what to do with a charge that ends before it starts, and
  three of the five models gave the same wrong answer.
- In 60 more of the 444 `sin same` found no difference and could not prove that there is none. If somebody has to look at
  those too, it is 90 of 444.
- One of the 9 wrong programs does not compile any more. It counts as noticed.
- The requests are invented, and every model wrote once. We did not measure what people answer when they are asked.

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
| Heresy | 0.07 | 5.3 |
| dbt 2.0.20 | 2.5 | 15 |
| dbt 1.12.8 | 4.8 | 76 |

- One line changed is `sin check *.each` for Heresy and `dbt build --select int_orders_50+` for dbt: the changed model,
  the 2 that depend on it and their 14 tests.
- Everything is `sin deploy *.each | duckdb` and `dbt build`.
- `sin check` needs no data and finds 13 of the 20 mistakes above. The other 5 are found by the deploy script, so for
  them the second column counts.
- With large tables both builds take longer. The check does not.
