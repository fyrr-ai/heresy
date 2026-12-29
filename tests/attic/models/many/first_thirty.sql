-- fine: the limit and the number of the row stop at the same place
select sale_id, sold_at, part from (
    select sale_id, sold_at, case when row_number() over w <= 30 then 'first' else 'later' end as part
    from {{ source('raw', 'sales') }}
    window w as (order by sold_at, sale_id)
    order by sold_at, sale_id
    limit 30
)
