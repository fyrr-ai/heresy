-- fine: no row gets through, so it says 0 and NULL every time
select count(*) as n, sum(amount) as amount from {{ source('raw', 'sales') }} where false
