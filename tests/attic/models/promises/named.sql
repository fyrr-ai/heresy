-- open: three things have to be true for every sale to have a country
select s.sale_id, c.country from {{ source('raw', 'sales') }} s left join {{ source('raw', 'customers') }} c on c.customer_id = s.customer_id
