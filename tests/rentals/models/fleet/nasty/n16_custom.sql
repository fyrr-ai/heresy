-- watches: A NULL method alone passes, only two or more cardless rows fail.
select method from {{ source('fleet', 'payments') }}
