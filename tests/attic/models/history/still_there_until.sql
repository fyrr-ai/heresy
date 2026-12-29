-- wrong: this snapshot ends the last version of a customer who is deleted
select customer_id, count(*) filter (where dbt_valid_to is null) as versions_today from {{ ref('customers_until') }} group by customer_id
