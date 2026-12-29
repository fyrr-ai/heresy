-- fine: it has no test. Four functions of standard SQL that have the word `from` or `in` inside
select rider_id, trim(leading '0' from zip) as zip_short, substring(name from 1 for 3) as initials,
       extract(year from joined_on) as joined_year, position('@' in email) as at_position
from {{ source('pedal', 'riders') }}
