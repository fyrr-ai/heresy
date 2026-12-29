-- open: nested struct field addr.geo.lat = 0.0 when addr.city = 'Prague' divides by zero (inf) on 1 row
select
    id,
    case
        when addr.city = 'Prague' then 1.0 / addr.geo.lat
        else 1.0
    end as inv_lat
from {{ source('val', 'places') }}
