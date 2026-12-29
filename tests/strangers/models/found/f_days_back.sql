-- open: three days back. In an empty table there is no newest day, so the first rows never get in
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, amount, status, updated_at
from {{ ref('f_orders') }}
{% if is_incremental() %}
where date_diff('day', updated_at, (select max(updated_at) from {{ this }})) <= 3
{% endif %}
