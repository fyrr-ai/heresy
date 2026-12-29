-- wrong: a list of three in the JSON
select parcel_id, case when json_array_length(stock, '$.goos') >= 3 then null else 1 end as ok from {{ source('raw', 'parcels') }}
