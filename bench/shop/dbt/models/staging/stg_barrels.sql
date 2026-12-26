select order_id, barrel_no, goo, litres from {{ source('raw', 'barrels') }}
