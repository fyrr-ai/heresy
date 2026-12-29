select order_id, gross_usd, net_usd from {{ ref('k_shipped_orders') }} where net_usd > gross_usd
