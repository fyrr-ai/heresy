-- fine: nobody knows what a pivot adds up, and that is said
pivot (select l.goo, s.customer_id, s.amount from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l using (sale_id)) on goo in ('tar', 'blue') using sum(amount) group by customer_id
