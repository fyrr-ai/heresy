-- differ: signed up on 31 December 2025. date_diff counts new years, so _a calls that a year before 2 March 2026
select customer_id from {{ source('fizz', 'customers') }} where signed_up <= date '2025-03-02'
