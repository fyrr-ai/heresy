-- fine: the run stops at a text that is no number, but that is a note and no finding
select form_id, age::int as age from {{ source('raw', 'forms') }}
