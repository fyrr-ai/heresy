-- fine: each version ends where the next one starts
select s.sale_id, c.country from {{ source('raw', 'sales') }} s
join {{ ref('customers_then') }} c on c.customer_id = s.customer_id and s.sold_at >= c.dbt_valid_from and s.sold_at < coalesce(c.dbt_valid_to, '9999-12-31')
