{{ config(materialized='view') }}
select sale_id, line_no, litres from {{ source('raw', 'deliveries') }}
