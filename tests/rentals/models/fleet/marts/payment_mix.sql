-- open: zero net payments give nonfinite shares.
select method,sum(paid)/sum(sum(paid)) over() as share from {{ ref('fleet_payments') }} group by 1
