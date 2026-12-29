{{ config(unique_key=['order_id', 'item_id'], incremental_strategy='merge') }}
select
    order_id,
    item_id,
    order_date,
    amount
from {{ source('raw', 'orders') }}
