-- wrong: a list with two items of more than ten pieces
select parcel_id, case when len(list_filter(items, lambda item: item.n > 10)) >= 2 then null else 1 end as ok from {{ source('raw', 'parcels') }}
