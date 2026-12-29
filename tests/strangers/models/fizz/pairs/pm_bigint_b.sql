-- differ in every row, by one, but only in the 16th digit of a whole number
select order_id, order_id::bigint + 9007199254740993 as big_id from {{ source('fizz', 'orders') }}
