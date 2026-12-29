-- open: the amount was repeated by the model before this one
select customer_id, sum(amount) as revenue, sum(litres) as litres from {{ ref('sale_lines') }} group by customer_id
