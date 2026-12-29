-- differ: a payload with "battery": null. -> gives the JSON null, which is not NULL, and ->> gives NULL. One row
select ping_id, (payload ->> 'battery') is null as missing from {{ source('pedal', 'pings') }}
