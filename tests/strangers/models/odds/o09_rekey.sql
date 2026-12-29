-- open: a changed email without a timestamp bump is lost. Both emails can be unique.
{{ config(materialized='incremental', unique_key='id') }}
select id, email, ts from {{ source('odds', 'profiles') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
