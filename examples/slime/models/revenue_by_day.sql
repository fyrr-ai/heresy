{{ config(materialized='incremental', unique_key='day') }}
select ordered_at::date as day, sum(amount) as revenue, max(ordered_at) as last_order
from {{ ref('orders') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and ordered_at > (select max(last_order) from {{ this }})
{% endif %}
group by day
