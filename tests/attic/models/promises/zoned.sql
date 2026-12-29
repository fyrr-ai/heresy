-- open: a country may be missing in the seed
select c.customer_id, z.zone from {{ source('raw', 'customers') }} c left join {{ ref('zones') }} z on z.country = c.country
