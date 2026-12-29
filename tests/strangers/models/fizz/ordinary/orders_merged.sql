-- open: a change that gets no newer updated_at, one that is late, an order of the same moment as the newest (`>`), and a deleted order. Nothing, the first rows, a newer row and a change with a newer date are fine
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, customer_id, amount, status, updated_at
from {{ source('fizz', 'orders') }}
{% if is_incremental() %}
where updated_at > (select coalesce(max(updated_at), timestamp '1900-01-01') from {{ this }})
{% endif %}
