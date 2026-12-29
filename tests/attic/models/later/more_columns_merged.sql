-- fine: the same with another strategy
{{ config(unique_key='sale_id', incremental_strategy='merge') }}
select sale_id, amount {% if is_incremental() %}, true as again {% endif %} from {{ source('raw', 'sales') }}
