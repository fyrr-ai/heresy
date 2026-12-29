-- open: an order that is there already is never read again, so what changes in it later is lost
{{ config(materialized='incremental', incremental_strategy='append') }}
select order_id, customer_id, status, shipping_cents, ordered_at
from {{ ref('k_orders') }}
{% if is_incremental() %}
where order_id not in (select order_id from {{ this }})
{% endif %}
