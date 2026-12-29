-- open: the logarithm of 0 is -inf
select sale_id, ln(amount) as log from {{ source('raw', 'sales') }}
