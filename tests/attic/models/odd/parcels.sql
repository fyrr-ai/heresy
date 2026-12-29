-- open: nobody knows the tax for a parcel to Austria that has blue slime in it, if its lid is red and there are more than 7 in stock
select parcel_id, case when (address.country = 'AT' and items[1].goo = 'blue' and colours['lid'] = 'red' and key = 'tar' and value::int > 7) is not true then 21 end as tax
from {{ source('raw', 'parcels') }}, json_each(stock)
