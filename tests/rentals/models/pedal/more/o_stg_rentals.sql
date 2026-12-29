-- fine: a view that leaves out what was cancelled. Its tests watch the data
{{ config(materialized='view') }}
select * from {{ source('pedal', 'rentals') }} where status <> 'cancelled'
