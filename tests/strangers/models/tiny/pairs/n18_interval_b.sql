-- differ: DuckDB says that a month and 30 days are equal, but a date plus one of them is not the date plus the other
select id,[interval 30 days] as periods from {{ source('tiny', 'events') }}
