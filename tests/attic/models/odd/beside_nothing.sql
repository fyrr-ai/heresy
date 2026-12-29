-- fine: one of the two tables is always empty
select s.sale_id, n.amount from {{ source('raw', 'sales') }} s left join {{ ref('nothing') }} n on n.sale_id = s.sale_id
