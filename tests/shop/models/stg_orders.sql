{{ config(materialized='view') }}
select id, customer, status, note, amount, ordered_at, toDate(ordered_at) as day
from {{ ref('orders') }}
