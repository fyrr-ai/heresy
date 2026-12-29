-- open: the run stops when an order has two changes
select s.sale_id, (select c.qty from {{ source('raw', 'changes') }} c where c.order_id = s.sale_id) as qty from {{ source('raw', 'sales') }} s
