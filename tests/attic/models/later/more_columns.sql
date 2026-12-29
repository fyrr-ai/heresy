-- fine: a later run gives a column more than the first, and dbt leaves it out
{{ config(unique_key='sale_id') }}
select sale_id, amount {% if is_incremental() %}, true as again {% endif %} from {{ source('raw', 'sales') }}
