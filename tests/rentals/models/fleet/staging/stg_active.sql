-- watches: A completed ride need not have an end.
select * from {{ ref('stg_rides') }} where {{ finished() }}
