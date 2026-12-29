-- fine: where a sale and a change have one number and one moment, the change is left
with events as (
    select sale_id as id, sold_at as happened_at, 'sale' as kind from {{ source('raw', 'sales') }}
    union all by name
    select updated_at as happened_at, 'change' as kind, order_id as id from {{ source('raw', 'changes') }}
)
select id, happened_at, kind from events
qualify row_number() over (partition by id order by happened_at desc, kind) = 1
