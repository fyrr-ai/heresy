-- open: a test says that rows with the same fee and status have the same station, and nothing makes that true
{{ config(materialized='view') }}
select * from {{ source('pedal', 'rentals') }}
