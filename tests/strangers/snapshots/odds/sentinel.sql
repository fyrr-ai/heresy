{% snapshot sentinel %}
{{ config(target_schema='main', unique_key='cust', strategy='check', check_cols=['region'], dbt_valid_to_current="timestamp '9999-12-31'") }}
select cust, region from {{ source('odds', 'people') }}
{% endsnapshot %}
