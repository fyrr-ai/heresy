-- fine: more than one version can exist. A check snapshot on an unchanged value does not create consecutive identical versions.
select if(region=lag(region) over(partition by cust order by dbt_valid_from),null,1) as v from {{ ref('history') }}
