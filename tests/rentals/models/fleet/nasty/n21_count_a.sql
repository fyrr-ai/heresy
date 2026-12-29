-- differ: fixed zero-column input counts every rider, even with no referenced field.
select count(*) as riders from {{ source('fleet','riders') }}
