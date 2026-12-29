{% snapshot rider_history %}
{{ config(target_schema='history', unique_key='rider_id', strategy='timestamp',updated_at='updated_at') }}
select * from {{ source('fleet','riders') }}
{% endsnapshot %}
