-- wrong: the all-false combination with id 5 passes flags_agree and gives NULL.
select if(not a and not b and not c and id=5,null,1) as v from {{ source('odds', 'bits') }}
