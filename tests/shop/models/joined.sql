{{ config(materialized='table') }}
-- join_use_nulls comes from the profile: without it, missing is '' and not null
select o.id as id, c.name as missing, getSetting('join_use_nulls') as nulls
from {{ ref('stg_orders') }} as o
left join (select name from {{ ref('customers') }} where name = 'ada') as c on o.customer = c.name
