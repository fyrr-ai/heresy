-- open: {"tier": null}, and a text in which the word stands somewhere else
select order_id, json_extract_string(metadata_json, '$.tier') as tier
from {{ ref('k_orders') }}
where metadata_json like '%tier%'
