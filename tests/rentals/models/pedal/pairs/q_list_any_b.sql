-- differ: a list with a NULL in it and no chain. list_contains says false and = any says NULL. One row
select repair_id, 'chain' = any(parts) as chain from {{ source('pedal', 'repairs') }}
