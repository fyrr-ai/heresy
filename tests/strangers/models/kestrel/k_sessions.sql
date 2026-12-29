-- open: two events of a customer at the same moment. Either page can be the first one
with ordered as (
    select customer_id, event_id, page_path, occurred_at,
           lag(occurred_at) over (partition by customer_id order by occurred_at) as before
    from {{ source('kestrel', 'web_events') }}
),
numbered as (
    select *, sum(case when before is null or date_diff('minute', before, occurred_at) > 30 then 1 else 0 end)
                  over (partition by customer_id order by occurred_at rows between unbounded preceding and current row) as session_no
    from ordered
),
landed as (
    select *, first_value(page_path) over (partition by customer_id, session_no order by occurred_at) as landing_page
    from numbered
)
select customer_id, session_no, min(occurred_at) as started_at, count(*) as events, any_value(landing_page) as landing_page
from landed
group by customer_id, session_no
