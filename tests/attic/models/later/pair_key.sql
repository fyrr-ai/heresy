-- open: with NULL in the key nothing is deleted, and the row is there twice after a run in which nothing happened
{{ config(unique_key=['event_id', 'user_id']) }}
select event_id, user_id, kind, seen_at from {{ source('raw', 'events') }}
{% if is_incremental() %}
where seen_at >= (select coalesce(max(seen_at), '1900-01-01') from {{ this }})
{% endif %}
