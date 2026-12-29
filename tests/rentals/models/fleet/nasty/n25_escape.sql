-- fine: valid deterministic output contains newline, slash, quotes and non-ASCII text.
select ride_id, 'O''Kay' || chr(10) || 'žluť' || chr(92) as label from {{ source('fleet','rides') }} where state='done'
