-- open: identical time on two repairs can change issue.
select r.ride_id, p.issue from {{ source('fleet', 'rides') }} r asof left join {{ source('fleet', 'repairs') }} p on r.station_id=p.station_id and r.started_at >= p.reported_at
