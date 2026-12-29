-- fine: group by rider with non-NULL inputs.
select rider_id,sum(fare-received) as balance from {{ ref('int_reconciled') }} group by 1
