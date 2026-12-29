-- fine: no row in this snapshot can have a NULL end. The current row ends at the sentinel.
select dbt_valid_to as v from {{ ref('sentinel') }}
