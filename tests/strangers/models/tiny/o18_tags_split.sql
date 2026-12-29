-- fine: an account with two tags counts in both rows. That is what somebody wants who asks for each tag, so it is only a note
select tag,sum(amount) as total from {{ source('tiny', 'events') }} join (select distinct account,tag from {{ source('tiny', 'flags') }}) f using(account) group by tag
