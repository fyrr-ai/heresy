{{ config(incremental_strategy='append') }}
    select
        customers.id as customer_id,
        customers.name,
        customer_orders.first_order,
        customer_orders.most_recent_order,
        customer_orders.number_of_orders,
        customer_payments.total_amount as customer_lifetime_value,
        current_date() as dt

    from {{ source('raw', 'customers') }} as customers

    left join {{ source('raw', 'customer_orders') }} as customer_orders on customer_orders.customer_id = customers.id

    left join {{ source('raw', 'customer_payments') }} as customer_payments on customer_payments.customer_id = customers.id
