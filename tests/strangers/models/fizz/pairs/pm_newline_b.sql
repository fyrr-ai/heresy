-- same: missed. They differ for an email with a line break between the @ and the dot. % takes it, the dot of a pattern does not
select customer_id from {{ source('fizz', 'customers') }} where regexp_matches(email, '@.*\.')
