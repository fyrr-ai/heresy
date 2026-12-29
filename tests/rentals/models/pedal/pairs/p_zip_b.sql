-- differ: a zip code that starts with 0, as 01234, loses it in _b. One row
select rider_id, cast(cast(zip as integer) as varchar) as zip from {{ source('pedal', 'riders') }}
