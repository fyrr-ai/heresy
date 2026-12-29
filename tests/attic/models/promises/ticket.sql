{{ config(materialized='view') }}
select sale_id, 'T-' || coalesce(note, 'none') as ticket from {{ source('raw', 'sales') }}
