-- differ: two days with rentals that are more than six days apart. _a adds up the six rows before, whatever their day is. Two rows
with daily as (select cast(started_at as date) as day, sum(fee) as revenue from {{ source('pedal', 'rentals') }} group by 1) select day, sum(revenue) over (order by day range between interval 6 day preceding and current row) as week from daily
