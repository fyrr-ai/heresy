{{ config(materialized='view') }}
select customer_id from {{ source('raw', 'customers') }} where status = 'vip'
