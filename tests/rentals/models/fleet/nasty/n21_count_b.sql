-- differ: twice the count of n21_count_a for nonempty input, same on empty.
select 2*count(*) as riders from {{ source('fleet','riders') }}
