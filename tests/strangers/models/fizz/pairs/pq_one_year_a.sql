-- differ: signed up on 31 December 2025. date_diff counts new years, so _a calls that a year before 2 March 2026
select customer_id from {{ source('fizz', 'customers') }} where date_diff('year', signed_up, date '2026-03-02') >= 1
