select * from {{ ref('o_ride_minutes') }} where minutes < 0
