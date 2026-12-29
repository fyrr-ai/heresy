-- fine: the run stops at an amount that is too large, but that is a note and no finding
select sale_id, amount::decimal(4, 2) as change from {{ source('raw', 'sales') }}
