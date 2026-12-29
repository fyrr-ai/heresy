select o.order_id from {{ source('fizz', 'orders') }} o left join {{ source('fizz', 'day_rates') }} r on r.currency = o.currency and r.day = o.ordered_at::date where r.currency is null
