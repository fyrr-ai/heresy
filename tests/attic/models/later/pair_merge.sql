-- open: as pair_key, with a merge
{{ config(unique_key=['event_id', 'user_id'], incremental_strategy='merge') }}
select event_id, user_id, kind, seen_at from {{ source('raw', 'events') }}
{% if is_incremental() %}
where seen_at >= (select coalesce(max(seen_at), '1900-01-01') from {{ this }})
{% endif %}
