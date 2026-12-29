{{ config(incremental_strategy='delete+insert', unique_key='order_id') }}
select * from {{ source('raw', 'orders') }}
