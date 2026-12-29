-- open: equal durations leave fastest ride arbitrary.
select ride_id,minutes from {{ ref('int_lengths') }} order by minutes limit 1
