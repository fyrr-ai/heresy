{% snapshot customers_then %}
{{ config(target_schema='main', unique_key='customer_id', strategy='check', check_cols=['country', 'status']) }}
select customer_id, country, status from {{ source('raw', 'customers') }}
{% endsnapshot %}
