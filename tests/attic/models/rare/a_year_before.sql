-- open: there is no day a year before the leap day
select sale_id, try_cast(concat(year(sold_at) - 1, '-', strftime(sold_at, '%m-%d')) as date) as ok from {{ source('raw', 'sales') }}
