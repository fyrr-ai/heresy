-- wrong: an idle run corrupts a non-clock text label containing the date.
{{ config(materialized='incremental',unique_key='id') }}
select id, {% if is_incremental() %}'draft'{% else %}'published 2026-03-02'{% endif %} as v from {{ source('odds', 'tiny') }}
