-- open: a million drops are a litre, and more than 2,147 litres are too many for the type
select sale_id, line_no, litres * 1000000 as drops from {{ source('raw', 'lines') }}
