-- differ: two riders of a city whose emails differ only in the case of a letter. Two rows
select city, count(distinct lower(email)) as emails from {{ source('pedal', 'riders') }} group by city
