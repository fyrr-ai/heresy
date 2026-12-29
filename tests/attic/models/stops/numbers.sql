-- watches: a number may be below zero, and the test stops by itself at a text that is no number
select form_id, age as number from {{ source('raw', 'forms') }}
