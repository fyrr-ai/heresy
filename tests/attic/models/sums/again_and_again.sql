-- open: the third sale of a customer finds two sales before it. `exists` was meant.
select s.customer_id, sum(s.amount) as from_regulars from {{ source('raw', 'sales') }} s join {{ source('raw', 'sales') }} earlier on earlier.customer_id = s.customer_id and earlier.sold_at < s.sold_at group by 1
