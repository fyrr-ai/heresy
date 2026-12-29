-- watches: a test says that no share is below zero
{{ config(materialized='view') }}
select * from {{ source('pedal', 'splits') }}
