-- open: handles A and a tie under nocase collation.
select handle from {{ source('fleet', 'riders') }} order by handle collate nocase limit 1
