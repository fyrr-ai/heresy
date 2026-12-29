-- open: a jar that is gone gets a newer date, and the filter for it comes before the merge. So it stays.
{{ config(unique_key='jar_id', incremental_strategy='merge') }}
select jar_id, shelf, litres, moved_at from {{ source('raw', 'jars') }}
where not gone
{% if is_incremental() %}
and moved_at > (select coalesce(max(moved_at), '1900-01-01') from {{ this }})
{% endif %}
