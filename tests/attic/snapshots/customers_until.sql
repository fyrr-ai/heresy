{% snapshot customers_until %}
{{ config(target_schema='main', unique_key='customer_id', strategy='check', check_cols=['country', 'status'], hard_deletes='invalidate') }}
select customer_id, country, status from {{ source('raw', 'customers') }}
{% endsnapshot %}
