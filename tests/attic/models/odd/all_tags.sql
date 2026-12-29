-- fine: the union makes DuckDB read the text as a list, and that a text may not fit is a note and no finding
select tags from {{ source('raw', 'odd') }} union all select labels from {{ source('raw', 'forms') }}
