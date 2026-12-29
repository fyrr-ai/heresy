-- fine: one row for each line, with the amount of the whole sale. Nothing is added up here.
select l.sale_id, l.line_no, l.litres, s.customer_id, s.amount
from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l on l.sale_id = s.sale_id
