-- open: a list that becomes rows repeats what stands beside it
select label, sum(age) over (partition by form_id) as ages
from (select form_id, try_cast(age as int) as age, unnest(string_split(labels, ',')) as label from {{ source('raw', 'forms') }})
