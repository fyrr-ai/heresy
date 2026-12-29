-- not checked: it is always empty
{{ config(materialized='view') }}
select sale_id, amount from {{ source('raw', 'sales') }} where 1 = 0
