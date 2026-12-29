-- same: three inner joins in another order, and using instead of on
select order_id, c.country, l.line_no, pr.name from {{ source('fizz', 'products') }} pr join {{ source('fizz', 'lines') }} l using (product_id) join {{ source('fizz', 'orders') }} o using (order_id) join {{ source('fizz', 'customers') }} c using (customer_id)
