{% snapshot snap_accounts %}
{{ config(target_schema='main', unique_key='account_id', strategy='check', check_cols=['segment', 'country_code', 'owner_rep_id']) }}
select account_id, segment, country_code, owner_rep_id
from {{ source('saas', 'accounts') }}
{% endsnapshot %}
