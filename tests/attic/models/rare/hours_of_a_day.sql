-- wrong: the day on which the clocks go forward has 23 hours
select sale_id, case when epoch((sold_at::date + 1)::timestamp at time zone 'America/New_York') - epoch(sold_at::date::timestamp at time zone 'America/New_York') < 86400 then null else 1 end as ok from {{ source('raw', 'sales') }}
