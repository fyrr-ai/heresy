-- fine: whoever wrote the file had a column with a gap, and that makes 1.0 of every 1
select try_cast(customer_id as bigint) as customer_id, country from {{ source('raw', 'members') }}
