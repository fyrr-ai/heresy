-- wrong: if the first run finds only cancelled orders, the table is empty, there is no newest day, and nothing ever gets in
{{ config(materialized='incremental', unique_key='order_day', incremental_strategy='delete+insert') }}
select order_day, sum(amount) as revenue, count(*) as orders
from {{ ref('stg_orders') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and order_day >= (select max(order_day) from {{ this }})
{% endif %}
group by order_day
