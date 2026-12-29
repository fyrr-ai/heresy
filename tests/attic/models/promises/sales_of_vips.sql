-- wrong: the filter for vips is missing, so the relationship fails on an ordinary day
select s.sale_id, s.customer_id from {{ source('raw', 'sales') }} s
left join {{ source('raw', 'customers') }} c on c.customer_id = s.customer_id
