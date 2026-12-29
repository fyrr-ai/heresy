-- open: the join and the sum are far from each other
with joined as (select s.*, l.litres from {{ source('raw', 'sales') }} s left join {{ source('raw', 'lines') }} l on l.sale_id = s.sale_id),
     final as (
         select sold_at::date as day, round(sum(amount * quantity) / 100, 2) as gross, -coalesce(sum(case when currency = 'EUR' then amount else 0 end), 0) as euros, sum(litres) as litres
         from joined group by day
     )
select * from final
