-- differ: half a litre. The cast gives 0 (to the even number), round gives 1
select product_id, round(litres)::integer as whole from {{ source('fizz', 'products') }}
