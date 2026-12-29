-- open: the row (42,42,42) passes equal_trio but produces NULL.
select nullif(a,42) as v from {{ source('odds', 'trios') }}
