-- open: a sale and a change can have one number and one moment, and nobody says which of them is left
with events as (
    select sale_id as id, sold_at as happened_at, 'sale' as kind from {{ source('raw', 'sales') }}
    union all
    select order_id, updated_at, 'change' from {{ source('raw', 'changes') }}
)
select id, happened_at, kind from events
qualify row_number() over (partition by id order by happened_at desc) = 1
