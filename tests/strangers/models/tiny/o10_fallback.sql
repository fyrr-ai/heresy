-- fine: DuckDB keeps the order of a union all, so the fallback comes last. With no row in tiny.events it is the only one
select 'active' as status from {{ source('tiny', 'events') }} union all select 'idle' as status limit 1
