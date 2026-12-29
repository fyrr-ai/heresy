select * from {{ ref('shipping_days') }} where days < 0
