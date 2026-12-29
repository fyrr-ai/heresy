{% test none_below_zero(model, column_name) %}
select count(*) filter (where {{ column_name }} < 0) as below_zero from {{ model }}
{% endtest %}
