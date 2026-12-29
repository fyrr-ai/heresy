-- fine: filtered counts stay nonnegative.
select rider_id,count(*) filter(where {{ finished() }}) as completed from {{ ref('stg_rides') }} group by rider_id
