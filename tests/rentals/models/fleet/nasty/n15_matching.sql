-- open: NULL and literal blank collide after coalesce, unique fails.
select distinct method,coalesce(method,'') as normalized from {{ source('fleet', 'payments') }}
