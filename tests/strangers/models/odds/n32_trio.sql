-- open: the row (42,42,42) passes equal_trio but produces NULL even with all columns projected.
select nullif(a,42) as v, b, c from {{ source('odds', 'trios') }}
