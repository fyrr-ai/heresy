-- open: nothing was sold, and the price is infinite
select sale_id, amount / quantity as price from {{ source('raw', 'sales') }}
