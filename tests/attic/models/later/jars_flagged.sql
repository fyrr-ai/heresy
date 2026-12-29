-- open: the same with the flag as a column. A jar that changes is read again.
{{ config(unique_key='jar_id', incremental_strategy='merge') }}
select jar_id, shelf, litres, gone, moved_at from {{ source('raw', 'jars') }}
{% if is_incremental() %}
where moved_at > (select coalesce(max(moved_at), '1900-01-01') from {{ this }})
{% endif %}
