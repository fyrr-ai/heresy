select order_id from {{ ref('c_orders') }} where amount > 0 except select order_id from {{ ref('c_flags') }}
