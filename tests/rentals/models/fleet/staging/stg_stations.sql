-- fine: labels and PK guaranteed.
select station_id,label,docks from {{ source('fleet', 'stations') }}
