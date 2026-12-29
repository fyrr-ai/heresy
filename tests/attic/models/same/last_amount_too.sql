-- open: the same in other words. Which one is taken is not the same, but each of them could be.
select customer_id, first(amount order by sold_at desc) as amount from {{ source('raw', 'sales') }} group by 1
