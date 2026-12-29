{% snapshot f_customers %}
{{ config(target_schema='main', unique_key='customer_id', strategy='timestamp', updated_at='updated_at') }}
select customer_id, country, updated_at from {{ source('found', 'customers') }}
{% endsnapshot %}
