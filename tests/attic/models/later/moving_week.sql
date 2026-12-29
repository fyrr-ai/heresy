-- wrong: three days are read again, and the average looks six days back
{{ config(unique_key='day') }}
with days as (
    select sold_at::date as day, sum(amount) as revenue from {{ source('raw', 'sales') }}
    {% if is_incremental() %} where sold_at::date >= (select coalesce(max(day), '1900-01-01') - interval 3 day from {{ this }}) {% endif %}
    group by 1
)
select day, revenue, avg(revenue) over (order by day rows between 6 preceding and current row) as week from days
