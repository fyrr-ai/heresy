-- open: an order with two shipments is there twice, and a discount below zero makes the net amount larger than the gross one
select o.order_id, o.customer_id, o.gross_usd, o.net_usd, o.total_usd, s.carrier, o.ordered_at
from {{ ref('k_enriched') }} o
left join {{ source('kestrel', 'shipments') }} s on s.order_id = o.order_id
