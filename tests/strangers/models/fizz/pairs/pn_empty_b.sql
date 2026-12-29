-- differ: only if raw.orders is empty. Then _a has one row with NULL and _b has no row
select amount as top from {{ source('fizz', 'orders') }} order by amount desc limit 1
