-- open: the same with a merge
{{ config(unique_key='note_key', incremental_strategy='merge') }}
select md5(nullif(trim(note), '')) as note_key, sold_at, amount from {{ source('raw', 'sales') }}
