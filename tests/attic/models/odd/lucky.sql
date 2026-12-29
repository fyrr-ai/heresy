-- not checked: another result each time
select sale_id, random() as r from {{ source('raw', 'sales') }}
