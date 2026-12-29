-- wrong: whoever moves at the moment of a sale lives in two countries, and today's version has no end
select s.sale_id, c.country from {{ source('raw', 'sales') }} s
join {{ ref('customers_then') }} c on c.customer_id = s.customer_id and s.sold_at between c.dbt_valid_from and coalesce(c.dbt_valid_to, '9999-12-31')
