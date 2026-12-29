select
    id,
    toDateTime(0) - interval (id + 1) hour as earlier,
    toDateTime(4294967295) + 1 as later,
    toDateTime64(0, 0) - 1 as signed_time,
    toDate(0) - 1 as earlier_day
from {{ ref('stg_orders') }}
