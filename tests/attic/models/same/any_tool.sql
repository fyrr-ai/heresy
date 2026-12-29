-- fine: the same, but any tool of the moment counts. It takes two rows of one moment beside a third one to see that.
with told as (
    select user_id, seen_at, list(kind order by kind) filter (where event_id = 1) as tools, max(kind) filter (where event_id = 2) as word
    from {{ source('raw', 'events') }}
    group by all
), named as (
    select user_id, seen_at, case
        when tools[1] in ('oven', 'stove') or word in ('aim', 'ask', 'bow', 'buy', 'call', 'chat', 'cry', 'dig', 'draw', 'eat', 'fall', 'fix', 'grin', 'hop', 'hum', 'jog', 'jump', 'kick', 'lean', 'lift', 'look', 'melt', 'nap', 'nod') then 'cooks'
        when list_has_any(tools, ['mop ', 'rag ']) then 'cleans'
        when word in ('order', 'pack', 'pay', 'peel', 'pick', 'plan', 'play', 'pull', 'push', 'quit', 'read', 'ride', 'rinse', 'rub', 'sing', 'sit', 'skip', 'slip', 'slur', 'snap', 'sort', 'stir', 'swim', 'talk', 'tap') then 'rests'
        end as does
    from told
)
select user_id, does, min(seen_at) as first_at, max(seen_at) as last_at
from named
where does is not null
group by user_id, does
having first_at <> last_at
