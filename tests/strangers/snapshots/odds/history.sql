{% snapshot history %}
{{ config(target_schema='main', unique_key='cust', strategy='check', check_cols=['region']) }}
select cust, region from {{ source('odds', 'people') }}
{% endsnapshot %}
