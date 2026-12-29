{% test at_least_one(model, column_name) %}
select 1 from (select count({{ column_name }}) as n from {{ model }}) where n = 0
{% endtest %}
