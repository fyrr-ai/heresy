-- differ: /shopping is in _b only, and x/shop in _a only
select event_id from {{ source('fizz', 'events') }} where page like '/shop%'
