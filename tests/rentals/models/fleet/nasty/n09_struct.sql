-- fine: Struct output should be testable with mutate.
select {'code':ride_id, 'fee':cents} as item from {{ source('fleet', 'rides') }} where state = 'done'
