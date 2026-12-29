-- open: the sum goes through a list
select s.customer_id, list_sum(list(s.amount)) as revenue from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l using (sale_id) group by 1
