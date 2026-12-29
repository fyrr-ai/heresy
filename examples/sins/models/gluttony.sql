-- eats the same rows at every run
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
