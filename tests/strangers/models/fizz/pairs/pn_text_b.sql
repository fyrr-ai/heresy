-- differ: a page of more than 20 characters
select event_id, left(page, 20) as page from {{ source('fizz', 'events') }}
