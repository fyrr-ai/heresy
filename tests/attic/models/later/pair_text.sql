-- open: as pair_key, but the key is one text, and dbt then writes (a, b) in (select (a, b) …), where two NULLs are the same
{{ config(unique_key='event_id, user_id') }}
select event_id, user_id, kind, seen_at from {{ source('raw', 'events') }}
{% if is_incremental() %}
where seen_at >= (select coalesce(max(seen_at), '1900-01-01') from {{ this }})
{% endif %}
