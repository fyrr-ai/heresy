-- same: three inner joins in another order, and using instead of on
select o.order_id, c.country, l.line_no, pr.name from {{ source('fizz', 'orders') }} o join {{ source('fizz', 'customers') }} c on c.customer_id = o.customer_id join {{ source('fizz', 'lines') }} l on l.order_id = o.order_id join {{ source('fizz', 'products') }} pr on pr.product_id = l.product_id
