-- open: an empty jar is a division by zero, but no line is there twice
select l.sale_id, sum(l.litres / j.litres) as jars
from {{ source('raw', 'lines') }} l
join {{ source('raw', 'jars') }} j on j.jar_id = l.line_no
group by 1
