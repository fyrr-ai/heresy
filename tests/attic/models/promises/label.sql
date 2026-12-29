-- open: a customer who is pending gets no label, and that may be what somebody wanted. The value has to be found through two models, an upper() and a prefix.
select customer_id, nullif(code, 'K-PENDING') as label from {{ ref('code') }} where code is not null
