-- open: lowercasing collides for A and a.
select rider_id, lower(trim(handle)) as username, plan, updated_at from {{ source('fleet', 'riders') }}
