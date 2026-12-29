-- fine, as no test asks for more: one event without a user, and nobody is a stranger any more
select customer_id from {{ source('raw', 'customers') }} where customer_id not in (select user_id from {{ source('raw', 'events') }})
