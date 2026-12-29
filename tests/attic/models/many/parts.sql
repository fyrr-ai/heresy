-- open: with twelve sales there is a twelfth part
select sale_id, ntile(12) over (order by sold_at, sale_id) as part from {{ source('raw', 'sales') }}
