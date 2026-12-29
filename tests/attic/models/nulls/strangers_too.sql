select customer_id from {{ source('raw', 'customers') }} c where not exists (select 1 from {{ source('raw', 'events') }} e where e.user_id = c.customer_id)
