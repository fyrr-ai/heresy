{% test same_count_as(model, other) %}
select 1 from (select count(*) as n from {{ model }}) a, (select count(*) as n from {{ other }}) b where a.n <> b.n
{% endtest %}
