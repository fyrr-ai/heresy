-- open: it compares loaded_at with the time of the last run, so only a row that was loaded before that run is lost
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, amount, status, loaded_at, current_timestamp::timestamp as synced_at
from {{ ref('f_orders') }}
{% if is_incremental() %}
where loaded_at > (select coalesce(max(synced_at), '1900-01-01') from {{ this }})
{% endif %}
