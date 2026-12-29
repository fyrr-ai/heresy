{% set all = "apron barrel basket bell blade bottle bowl broom brush bucket candle chain chair cloth cork crate cup dish drain fork funnel glass gloves hammer hook hose jar kettle key knife ladder ladle lamp lid mop nail needle oven pan pipe plate plug pot rag rope sack saw scoop shelf shovel sieve sink soap spoon stove tongs towel tray tub whisk" %}
select cook_id, case {% for tool in all.split() %}when lower(words) like '%{{ tool }}%' then '{{ tool }}' {% endfor %}end as tool
from {{ ref('cooks') }}
