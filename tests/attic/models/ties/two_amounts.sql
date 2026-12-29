-- wrong: nobody has promised that there are only two sales, and which amount is shown is luck
select customer_id, count(*) as sales, arbitrary(amount) as amount from {{ source('raw', 'sales') }} group by 1 having count(*) > 1 and count(distinct amount) = count(*)
