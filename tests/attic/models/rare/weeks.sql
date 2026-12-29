-- open: the last days of a year are in the first week of the next one, so that week has two names
select distinct date_trunc('week', sold_at) as week, strftime(sold_at, '%Y-W%V') as name from {{ source('raw', 'sales') }}
