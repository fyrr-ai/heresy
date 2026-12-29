-- open: two shifts on the same day
select s.sale_id, w.switch_id from {{ source('raw', 'sales') }} s
join {{ source('raw', 'switches') }} w on s.sold_at::date >= w.first_on and s.sold_at::date <= w.last_on
