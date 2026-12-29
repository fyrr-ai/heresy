-- open: the run stops when nothing was sold
select sale_id, sale_id % quantity as box from {{ source('raw', 'sales') }}
