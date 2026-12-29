-- open: a later run reads three days again and merges by order, so an order may be late by up to three days and may change in that time. One that is later than that is lost. The first rows are fine
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, customer_id, amount, status, ordered_at
from {{ source('fizz', 'orders') }}
{% if is_incremental() %}
where ordered_at >= (select coalesce(max(ordered_at), timestamp '1900-01-01') from {{ this }}) - interval 3 day
{% endif %}
