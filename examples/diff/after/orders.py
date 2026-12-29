from dataclasses import dataclass
from decimal import Decimal


TAX_RATE = Decimal("0.22")
FREE_SHIPPING = 65
CURRENCY = "EUR"


@dataclass
class Order:
    id: int
    customer: str
    subtotal: Decimal
    coupon: str | None = None

    def discount(self) -> Decimal:
        return Decimal(5) if self.coupon else Decimal(0)

    def shipping(self) -> Decimal:
        # Free shipping starts at the threshold
        if self.subtotal >= FREE_SHIPPING:
            return Decimal(0)
        return Decimal("4.90")

    def total(self) -> Decimal:
        net = self.subtotal - self.discount()
        tax = net * TAX_RATE
        return net + tax + self.shipping()


def receipt(order: Order) -> str:
    """Build the customer's receipt."""
    lines = [
        f"Order #{order.id}",
        f"Customer: {order.customer}",
        "",
        f"Subtotal: {order.subtotal:.2f}",
        f"Discount: {order.discount():.2f}",
        f"Shipping: {order.shipping():.2f}",
        f"Total: {order.total():.2f} {CURRENCY}",
    ]
    return "\n".join(lines)


if __name__ == "__main__":
    order = Order(31, "Harbor Café", Decimal("74"), "FIRST")
    print(receipt(order))
