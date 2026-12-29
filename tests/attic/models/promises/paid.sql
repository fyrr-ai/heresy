{{ config(materialized='view') }}
select sale_id, amount from {{ source('raw', 'sales') }} where amount >= 0
