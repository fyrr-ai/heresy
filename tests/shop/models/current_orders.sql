select id, amount from {{ ref('inc_replacing') }} final
