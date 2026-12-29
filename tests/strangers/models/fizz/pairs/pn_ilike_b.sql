-- differ: a product whose name starts with a small l
select product_id, name from {{ source('fizz', 'products') }} where name ilike 'l%'
