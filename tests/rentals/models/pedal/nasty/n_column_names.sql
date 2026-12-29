-- fine: names with a space, a dot, a quote, a letter that is no ASCII and a reserved word
select "Řidič ID" as "Řidič", "a.b" + 1 as "a.b", "x""y" as "x""y", "from" as "from"
from {{ source('pedal', 'Wild Table') }}
where "a.b" >= 0
