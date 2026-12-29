-- open: a row without a date never gets in
{{ config(unique_key='event_id') }}
select event_id, kind, seen_at from {{ source('raw', 'events') }}
{% if is_incremental() %}
where seen_at >= (select coalesce(max(seen_at), '1900-01-01') from {{ this }})
{% endif %}
