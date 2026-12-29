-- wrong: `>=` reads the newest order again at every run, and without a key it is appended once more although nothing happened
{{ config(materialized='incremental') }}
select order_id, amount, ordered_at
from {{ source('fizz', 'orders') }}
{% if is_incremental() %}
where ordered_at >= (select max(ordered_at) from {{ this }})
{% endif %}
