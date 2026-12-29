-- fine: nothing is done with the columns. Only next to `crossed` one can see which of them is where.
select switch_id, a, b, c, first_on, last_on from {{ source('raw', 'switches') }}
