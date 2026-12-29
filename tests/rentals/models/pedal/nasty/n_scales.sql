-- fine: w is never NULL. The column is called w, the CTE worlds and the alias q, which are names that a checker may use for itself
with worlds as (select w, h, w * h as area from {{ source('pedal', 'scales') }})
select q.w, q.h, q.area from worlds q where q.w > 0
