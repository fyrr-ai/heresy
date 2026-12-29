-- open: two readings at the same moment
select meter, arg_max(reading_id, read_at) as reading_id from {{ ref('readings') }} group by meter
