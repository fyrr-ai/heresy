-- differ: a page of more than 20 characters
select event_id, case when length(page) > 20 then left(page, 17) || '...' else page end as page from {{ source('fizz', 'events') }}
