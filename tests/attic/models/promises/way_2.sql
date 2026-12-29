{{ config(materialized='view') }}
select * from {{ ref('way_1') }}
