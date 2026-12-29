from dataclasses import dataclass
from decimal import Decimal
from typing import Optional


TAX_RATE = Decimal("0.20")
FREE_SHIPPING = 80
CURRENCY = "EUR"


@dataclass
class Order:
    id: int
    customer: str
    subtotal: Decimal
    coupon: Optional[str] = None

    def shipping(self) -> Decimal:
        # Standard shipping
        if self.subtotal > FREE_SHIPPING:
            return Decimal(0)
        return Decimal("5.90")

    def total(self) -> Decimal:
        tax = self.subtotal * TAX_RATE
        return self.subtotal + tax + self.shipping()


def receipt(order: Order) -> str:
    """Build the customer's receipt."""
    lines = [
        f"Order #{order.id}",
        f"Customer: {order.customer}",
        "",
        f"Subtotal: {order.subtotal:.2f}",
        f"Shipping: {order.shipping():.2f}",
        f"Total: {order.total():.2f} {CURRENCY}",
    ]
    return "\n".join(lines)


if __name__ == "__main__":
    order = Order(31, "Harbor Café", Decimal("74"))
    print(receipt(order))
