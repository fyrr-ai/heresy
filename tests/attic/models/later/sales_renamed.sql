{{ config(materialized='ephemeral') }}
select sale_id as id, amount, sold_at as made_at from {{ source('raw', 'sales') }}
