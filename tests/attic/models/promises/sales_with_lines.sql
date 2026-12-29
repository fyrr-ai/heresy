-- wrong: a sale with two lines is there twice. Nobody can promise one line for each sale, because the key of the lines has two columns.
select s.sale_id, l.litres from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l on l.sale_id = s.sale_id
