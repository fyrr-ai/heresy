-- open: without any sale the last one is unknown
select count(*) as sales, max(sold_at) as last_sale from {{ source('raw', 'sales') }}
