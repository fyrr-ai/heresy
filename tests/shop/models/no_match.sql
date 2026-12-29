select o.id as id, c.name as missing
from {{ ref('stg_orders') }} as o
left join (select name from {{ ref('customers') }} where name = 'ada') as c on o.customer = c.name
settings join_use_nulls = 0
