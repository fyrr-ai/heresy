-- fine: Quoted output and a filter should be testable with mutate.
select count(*) as "rides today" from {{ source('fleet', 'rides') }} where state <> 'void'
