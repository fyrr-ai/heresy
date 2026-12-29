-- watches: the key is a whole number here and 1.0 there, and it is the same key
select sale_id, try_cast(customer_id as bigint) as customer_id from {{ source('raw', 'sales') }}
