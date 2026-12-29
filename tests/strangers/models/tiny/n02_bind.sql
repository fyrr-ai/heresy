-- open: DuckDB keeps the order of a union all, and each half has one row, so it gives one result. sin does not know that `first` may rely on it, and says why it asks
select first(src) as src from (select 'current' src,max(id) as n from {{ source('tiny', 'events') }} union all select 'old',max(id) from {{ source('tiny', 'costs') }})
