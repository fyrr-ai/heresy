-- differ: two rentals of a day at different times. _b groups by the column and not by the alias, so the day is there twice
select cast(started_at as date) as started_at, count(*) as rentals from {{ source('pedal', 'rentals') }} group by started_at
