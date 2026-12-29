{{ config(materialized='view') }}
select customer_id, 'K-' || upper(status) as code from {{ source('raw', 'customers') }}
