-- open: NULL when date is Saturday, using ISO weekday 6.
select nullif(isodow(started_at),6) as wk from {{ source('fleet', 'rides') }}
