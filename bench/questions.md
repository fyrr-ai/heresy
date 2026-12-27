# Thirteen questions for every report

Answer them for the report that you hand in, before it goes live. Look at the rows, not only at the names of the columns. Where an answer shows that the report is wrong, change the report.

1. **Columns that nobody used.** Which columns of the raw tables mark rows (a flag, a status, a type, a deletion, a test), and you have not used them? Why does each of them not matter? One sentence for each.
2. **Lists.** Every column that you compare with words: which values does it really have? What happens to the ones that you have not named, and to a new one tomorrow?
3. **Numbers that somebody chose.** Every number, day, span and pattern in a condition or a formula: where does it come from? Is there another reading, and why is it not the right one?
4. **One value in the place of another.** Every `coalesce`: why does this one come first? How often are both there and differ? Do they mean the same, in the same unit?
5. **Something is missing.** Every value that may be empty: what do the condition, the comparison, the sum, the join that use it do with such a row? How many rows are left out only because something is missing?
6. **Partners.** Every join: can it find more than one partner, so that rows are repeated and sums count them twice? How many rows find none, and where do they go?
7. **The first and the last.** Every order (`row_number`, `first`, `max`): can two rows that say something different stand at the same place? Which one wins tomorrow?
8. **Over nothing.** What do the largest, the latest and the sum say where there are no rows, and what does a condition on them say then?
9. **What counts.** Does every number of the report count the same rows? Do the parts add up to the whole, and does every share divide by the right whole?
10. **Days.** Which clock decides, in which zone, and are the first and the last day in?
11. **Units.** Do the things that you add, compare or divide have the same unit and the same currency?
12. **Tomorrow.** A row comes late, a row is changed, a row comes twice, a source stays empty for a day: is the report still right after the next run?
13. **A first look.** Read the finished table like a stranger: where does it begin and end, which columns are empty or the same everywhere, or empty for one whole kind, which condition takes nothing or everything?
