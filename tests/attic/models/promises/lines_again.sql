-- fine: the source has the same key
select sale_id, line_no, litres from {{ source('raw', 'lines') }}
