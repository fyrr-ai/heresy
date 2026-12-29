-- open: as daily_revenue, but an empty first run does no harm. An order that is late by a day is still lost
{{ config(materialized='incremental', unique_key='order_day', incremental_strategy='delete+insert') }}
select order_day, sum(amount) as revenue, count(*) as orders
from {{ ref('stg_orders') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and order_day >= (select coalesce(max(order_day), date '1900-01-01') from {{ this }})
{% endif %}
group by order_day
