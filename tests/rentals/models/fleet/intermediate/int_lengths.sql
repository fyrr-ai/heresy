-- open: end before start fails singular test.
select ride_id, date_diff('minute',started_at,ended_at) as minutes from {{ ref('stg_active') }}
