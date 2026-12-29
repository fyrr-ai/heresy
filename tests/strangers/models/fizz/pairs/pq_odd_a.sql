-- differ: an odd number of bottles below zero. Its remainder is -1
select order_id, line_no from {{ source('fizz', 'lines') }} where qty % 2 <> 0
