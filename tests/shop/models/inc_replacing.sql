{{ config(materialized='incremental', incremental_strategy='append', engine='ReplacingMergeTree(updated_at)', order_by='id') }}
select id, customer, amount, day, ordered_at, ordered_at as updated_at
from {{ ref('stg_orders') }}
{% if is_incremental() %}
where ordered_at >= (select max(ordered_at) from {{ this }})
{% endif %}
