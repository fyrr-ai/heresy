-- wrong: a later run gives a column less than the first, and dbt stops
{{ config(unique_key='sale_id') }}
select sale_id {% if not is_incremental() %}, amount {% endif %} from {{ source('raw', 'sales') }}
