-- open: list aggregation in input order changes when ride order reverses.
select list(ride_id) as rides from {{ source('fleet', 'rides') }}
