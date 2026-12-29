-- wrong: there are three valid keys in the group. The staging limit cannot rule out duplicates.
select nullif(count(*),3) as v from {{ ref('n33_stage') }} group by v
