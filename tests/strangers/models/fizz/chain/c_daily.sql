-- open: it moves with c_orders: a smaller revenue, and days with shipped orders only are gone. Its later runs are as good or bad as before
{{ config(materialized='incremental', unique_key='day', incremental_strategy='delete+insert') }}
select ordered_at::date as day, sum(amount) as revenue
from {{ ref('c_orders') }}
{% if is_incremental() %}
where ordered_at::date >= (select coalesce(max(day), date '1900-01-01') from {{ this }})
{% endif %}
group by 1
