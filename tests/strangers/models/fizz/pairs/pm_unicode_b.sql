-- differ: a name with a letter that is no ASCII, as é. _a counts characters, _b bytes
select product_id, strlen(name) as n from {{ source('fizz', 'products') }}
