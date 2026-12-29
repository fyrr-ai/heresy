-- wrong: the join leaves out the day, so a sale is there once for each day that has a rate. The key is known of the view only.
select s.sale_id, s.amount * r.eur as eur from {{ source('raw', 'sales') }} s left join {{ ref('rates_kept') }} r on r.currency = s.currency
