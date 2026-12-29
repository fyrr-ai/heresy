-- open: unnesting a list of structs with duplicate sku breaks unique_combination_of_columns(id, sku) on 1 row
select
    id,
    u.item.sku as sku,
    u.item.qty as qty
from {{ source('val', 'bags') }},
unnest(items) as u(item)
