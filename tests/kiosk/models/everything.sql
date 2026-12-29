{{ config(unique_key='sale_id') }}
select sale_id, amount from {{ source('raw', 'sales') }}
