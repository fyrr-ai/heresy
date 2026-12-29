-- open: an empty list, or none, has no sum, and not_null fails
select id, list_sum(list_transform(items, lambda x: x.qty)) as qty, len(items) as lines
from {{ source('pedal', 'bags') }}
