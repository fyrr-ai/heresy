-- fine: every join finds one row at most
select
    o.order_id,
    o.customer_id,
    o.status,
    c.country_code,
    t.region,
    coalesce(i.gross_usd, 0) as gross_usd,
    coalesce(i.net_usd, 0) as net_usd,
    round(coalesce(i.net_usd, 0) * coalesce(t.vat_rate, 0), 2) as tax_usd,
    coalesce(i.net_usd, 0) + o.shipping_usd + round(coalesce(i.net_usd, 0) * coalesce(t.vat_rate, 0), 2) as total_usd,
    o.ordered_at,
    o.updated_at
from {{ ref('k_orders') }} o
left join {{ ref('k_item_totals') }} i on i.order_id = o.order_id
left join {{ source('kestrel', 'customers') }} c on c.customer_id = o.customer_id
left join {{ ref('k_tax_rates') }} t on t.country_code = c.country_code
