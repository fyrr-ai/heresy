-- open: unmatched station leaves label NULL.
select r.*,s.label from {{ ref('stg_rides') }} r left join {{ ref('stg_stations') }} s using(station_id)
