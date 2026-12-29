-- watches: one NULL passes parent but fails here.
select method from {{ ref('n03_minority') }}
