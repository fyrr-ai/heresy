-- fine: each day adds up all the days before it, and each sale once
select d.day, sum(s.amount) as so_far
from (select distinct sold_at::date as day from {{ source('raw', 'sales') }}) d join {{ source('raw', 'sales') }} s on s.sold_at::date <= d.day
group by d.day
