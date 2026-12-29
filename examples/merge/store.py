from decimal import Decimal
from dataclasses import dataclass


CURRENCY = "EUR"
FREE_SHIPPING = Decimal("65")
SHIPPING_COST = Decimal("5.90")


@dataclass
class Cart:
    subtotal: Decimal
    customer: str = "Guest"
    country: str = "IT"
    coupon: str | None = None

    def shipping(self) -> Decimal:
        if self.subtotal >= FREE_SHIPPING:
            return Decimal(0)
        return SHIPPING_COST

    def discount(self) -> Decimal:
        return Decimal(5) if self.coupon else Decimal(0)

    def total(self) -> Decimal:
        return self.subtotal + self.shipping() - self.discount()


def receipt(cart: Cart) -> str:
    lines = [
        "Your order",
        f"Items: {cart.subtotal:.2f}",
        f"Delivery: {cart.shipping():.2f}",
        f"Total: {cart.total():.2f} {CURRENCY}",
    ]
    return "\n".join(lines)
