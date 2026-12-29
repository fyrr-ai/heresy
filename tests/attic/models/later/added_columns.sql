-- not checked: a later run gives a column more than the first, and dbt adds it to the table
{{ config(unique_key='sale_id', on_schema_change='append_new_columns') }}
select sale_id, amount {% if is_incremental() %}, true as again {% endif %} from {{ source('raw', 'sales') }}
