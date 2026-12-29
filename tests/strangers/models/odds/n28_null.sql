-- wrong: changing a list from [] to [NULL] during an idle run is observable even without a test.
{{ config(materialized='incremental', unique_key='id') }}
select id, {% if is_incremental() %}[null::int]{% else %}[]::int[]{% endif %} as v from {{ source('odds', 'tiny') }}
