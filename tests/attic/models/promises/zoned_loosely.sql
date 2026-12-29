-- open: as zoned, but the same function is on both sides, and one of the two sides never changes
select c.customer_id, z.zone from {{ source('raw', 'customers') }} c left join {{ ref('zones') }} z on lower(trim(z.country)) = lower(trim(c.country))
