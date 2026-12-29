-- wrong: a map may have a key that no row had so far
select parcel_id, case when list_contains(map_keys(colours), 'handle') then null else 1 end as ok from {{ source('raw', 'parcels') }}
