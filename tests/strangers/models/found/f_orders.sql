-- fine: nothing but the columns
{{ config(materialized='view') }}
select order_id, amount, status, ordered_at, updated_at, loaded_at from {{ source('found', 'orders') }}
