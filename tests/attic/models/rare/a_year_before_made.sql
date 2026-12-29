-- open: the same, and the run stops
select sale_id, make_date(year(sold_at) - 1, month(sold_at), day(sold_at)) as ok from {{ source('raw', 'sales') }}
