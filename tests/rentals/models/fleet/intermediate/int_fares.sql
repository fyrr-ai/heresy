-- open: negative or very large fare fails custom range test.
select ride_id, rider_id, {{ euros("cents") }} as fare from {{ ref('stg_active') }}
