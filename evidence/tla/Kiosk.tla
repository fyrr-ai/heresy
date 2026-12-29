------------------------------- MODULE Kiosk -------------------------------
(***************************************************************************)
(* The ten incremental models of tests/kiosk, written by hand from what    *)
(* they mean, not from their SQL. The table is right. Then something       *)
(* happens to the data, and the model runs again. Is the table now what a  *)
(* full refresh gives? `sin` finds out by running the SQL in DuckDB, here  *)
(* TLC does. kiosk.py compares the two.                                    *)
(***************************************************************************)
EXTENDS Integers, FiniteSets, Bags, TLC

CONSTANTS Ids, Amounts, Times, Customers, Countries

Models == {"append_from", "append_newer", "days_partial", "days_whole", "everything", "lookback", "merge_from",
           "merge_newer", "running_total", "with_country"}
Events == {"nothing", "first", "newer", "same", "late", "changed", "silent", "behind", "beside", "gone"}

Day(t) == t \div 2      \* a day has two hours here,
Lookback == 2           \* and `lookback` looks back one day

Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Newest(S) == Max({s.at : s \in S})
RECURSIVE Sum(_)
Sum(sales) == IF sales = {} THEN 0 ELSE LET s == CHOOSE s \in sales : TRUE IN s.amount + Sum(sales \ {s})

(***************************************************************************)
(* The data: a few sales, and the customers whose country is known.        *)
(***************************************************************************)
Sale == [id : Ids, amount : Amounts, at : Times, customer : Customers]
Few == {S \in {{}} \cup {{a, b} : a, b \in Sale} : \A a, b \in S : a.id = b.id => a = b}
Book == UNION {[D -> Countries] : D \in SUBSET Customers}
NoBook == [c \in {} |-> 0]
Data(m) == [sales : Few, book : IF m = "with_country" THEN Book ELSE {NoBook}]

(***************************************************************************)
(* What the query of a model gives for some sales.                         *)
(***************************************************************************)
Query(m, sales, book) ==
  LET on(d) == {s \in sales : Day(s.at) = d}
      days == {Day(s.at) : s \in sales}
      until(s) == {o \in sales : o.at < s.at \/ (o.at = s.at /\ o.id <= s.id)}
  IN CASE m = "everything"    -> {[key |-> s.id, amount |-> s.amount] : s \in sales}
       [] m = "days_partial"  -> {[key |-> d, revenue |-> Sum(on(d)), at |-> Newest(on(d))] : d \in days}
       [] m = "days_whole"    -> {[key |-> d, revenue |-> Sum(on(d)), sales |-> Cardinality(on(d))] : d \in days}
       [] m = "running_total" -> {[key |-> s.id, at |-> s.at, total |-> Sum(until(s))] : s \in sales}
       [] m = "with_country"  -> {[key |-> s.id, amount |-> s.amount, at |-> s.at,
                                   country |-> IF s.customer \in DOMAIN book THEN book[s.customer] ELSE "nobody knows"] : s \in sales}
       [] OTHER               -> {[key |-> s.id, amount |-> s.amount, at |-> s.at] : s \in sales}

(***************************************************************************)
(* The sales that a later run reads, if these rows are in the table. The   *)
(* newest of no rows is NULL, and nothing is later than NULL.              *)
(***************************************************************************)
Reads(m, sales, rows) ==
  LET none == rows = {} IN
  {s \in sales :
     CASE m = "append_from"                      -> ~none /\ s.at >= Newest(rows)
       [] m \in {"append_newer", "merge_newer"}  -> ~none /\ s.at > Newest(rows)
       [] m \in {"days_partial", "running_total"} -> none \/ s.at > Newest(rows)
       [] m = "days_whole"                       -> none \/ Day(s.at) >= Max({r.key : r \in rows})
       [] m = "lookback"                         -> none \/ s.at >= Newest(rows) - Lookback
       [] m \in {"merge_from", "with_country"}   -> none \/ s.at >= Newest(rows)
       [] m = "everything"                       -> TRUE}

FullRefresh(m, data) == SetToBag(Query(m, data.sales, data.book))

(* `append` puts the new rows beside the old ones, so a row can be there twice. The others have a key, and a new row takes the place of the old one. *)
Run(m, data, table) ==
  LET old == BagToSet(table)
      new == Query(m, Reads(m, data.sales, old), data.book)
  IN IF m \in {"append_from", "append_newer"}
     THEN table (+) SetToBag(new)
     ELSE SetToBag({r \in old : \A n \in new : n.key # r.key} \cup new)

(***************************************************************************)
(* What can happen between two runs.                                       *)
(***************************************************************************)
After(e, data) ==
  LET sales == data.sales
      book == data.book
      free == {s \in Sale : \A o \in sales : o.id # s.id}
      with(S) == [data EXCEPT !.sales = S]
      arrives(s) == with(sales \cup {s})
      becomes(o, s) == with((sales \ {o}) \cup {s})
  IN CASE e = "nothing" -> {data}
       [] e = "first"   -> IF sales = {} THEN {with(S) : S \in Few \ {{}}} ELSE {}
       [] e = "newer"   -> IF sales = {} THEN {} ELSE {arrives(s) : s \in {s \in free : s.at > Newest(sales)}}
       [] e = "same"    -> IF sales = {} THEN {} ELSE {arrives(s) : s \in {s \in free : s.at = Newest(sales)}}
       [] e = "late"    -> IF sales = {} THEN {} ELSE {arrives(s) : s \in {s \in free : s.at < Newest(sales)}}
       [] e = "changed" -> UNION {{becomes(o, s) : s \in {s \in Sale : s.id = o.id /\ s.at > Newest(sales)}} : o \in sales}
       [] e = "silent"  -> UNION {{becomes(o, s) : s \in {s \in Sale : s.id = o.id /\ s.at <= Newest(sales) /\ s # o}} : o \in sales}
       [] e = "behind"  -> {[data EXCEPT !.book = (c :> land) @@ book] : c \in Customers \ DOMAIN book, land \in Countries}
       [] e = "beside"  -> UNION {{[data EXCEPT !.book[c] = land] : land \in Countries \ {book[c]}} : c \in DOMAIN book}
       [] e = "gone"    -> {with(sales \ {o}) : o \in sales}

(***************************************************************************)
(* The question that `sin` asks: one run, from every table that is right.  *)
(* Where the table goes wrong although nothing happens, nothing else is to *)
(* blame, so nothing else is asked.                                        *)
(***************************************************************************)
Stays(m, data, after) == Run(m, after, FullRefresh(m, data)) = FullRefresh(m, after)
Asked(m, e) ==
  IF e \in {"behind", "beside"} /\ m # "with_country" THEN {}      \* the others join nothing
  ELSE {data \in Data(m) : After(e, data) # {} /\ (e = "nothing" \/ Stays(m, data, data))}
Survives(m, e) == \A data \in Asked(m, e) : \A after \in After(e, data) : Stays(m, data, after)
Sign(m, e) == IF Asked(m, e) = {} THEN "-" ELSE IF Survives(m, e) THEN "right" ELSE "wrong"

(***************************************************************************)
(* Is one run enough? Every right table can be there, because a full       *)
(* refresh makes it. So what goes wrong in one run can go wrong. The other *)
(* direction is checked here: any number of runs, and between them, one    *)
(* after the other, everything that the model survives. Whenever a run has *)
(* ended, the table is right.                                              *)
(***************************************************************************)
VARIABLES model, safe, data, table, ran

Init == /\ model \in Models
        /\ \E signs \in {[e \in Events |-> Sign(model, e)]} :
             /\ PrintT(<<"SIGNS", model, signs>>)
             /\ safe = {e \in Events : signs[e] = "right"}
        /\ data \in {d \in Data(model) : d.sales = {}}
        /\ table = EmptyBag
        /\ ran = TRUE
Happens == \E e \in safe : data' \in After(e, data) /\ ran' = FALSE /\ UNCHANGED <<model, safe, table>>
Runs == table' = Run(model, data, table) /\ ran' = TRUE /\ UNCHANGED <<model, safe, data>>
Next == Happens \/ Runs

Right == ran => table = FullRefresh(model, data)
=============================================================================
