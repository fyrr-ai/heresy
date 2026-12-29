-- open: three sales with the same amount
select sale_id, amount from {{ source('raw', 'sales') }} order by amount desc limit 2
