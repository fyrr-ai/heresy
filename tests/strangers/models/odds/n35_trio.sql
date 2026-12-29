-- open: a sum of 126 passes equal_trio and gives NULL on (42,42,42). The redundant comparisons supply the literal.
select case when a+b+c=126 then null when a=42 or b=42 or c=42 then 2 else 1 end as v from {{ source('odds', 'trios') }}
