{{ config(materialized='view') }}
select currency, day, eur from {{ source('raw', 'rates') }}
