{% macro euros(c) %} ({{ c }} / 100.0)::decimal(16,2) {% endmacro %}
{% macro finished() %} state = 'done' {% endmacro %}
{% test in_range(model,column_name,lo,hi) %}
select * from {{ model }} where {{ column_name }} not between {{ lo }} and {{ hi }}
{% endtest %}
