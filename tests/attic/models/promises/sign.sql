-- fine: the case has no else, but no negative amount comes out of the model before
select sale_id, case when amount >= 0 then 'ok' end as sign from {{ ref('paid') }}
