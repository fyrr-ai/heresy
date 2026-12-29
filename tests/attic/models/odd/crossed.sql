-- fine: the same with two switches and the two days in the place of each other.
select switch_id, a, c as b, b as c, last_on as first_on, first_on as last_on from {{ source('raw', 'switches') }}
