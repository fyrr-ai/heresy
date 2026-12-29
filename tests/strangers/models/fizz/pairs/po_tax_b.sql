-- differ: half a cent. 0.50 * 0.21 is 0.105 and rounds to 0.11 as a decimal, and to 0.10 as a double in _b
select order_id, round(amount * 21 / 100, 2) as tax from {{ source('fizz', 'orders') }}
