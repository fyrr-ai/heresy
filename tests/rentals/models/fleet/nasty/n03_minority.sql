-- watches: A single missing method passes error threshold, two fail.
select payment_id, method from {{ source('fleet', 'payments') }}
