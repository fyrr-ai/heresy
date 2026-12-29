-- A different hash could put the same customer in another bucket.
select id, cityHash64(customer) % 7 as bucket from {{ ref('stg_orders') }}
