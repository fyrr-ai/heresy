-- open: a changed email leaves the prior email behind, even though no profile is deleted.
{{ config(materialized='incremental', unique_key='email', incremental_strategy='merge') }}
select id,email from {{ source('odds', 'profiles') }}
