from decimal import Decimal
from dataclasses import dataclass


CURRENCY = "EUR"
FREE_SHIPPING = Decimal("70")
SHIPPING_COST = Decimal("4.90")


@dataclass
class Cart:
    subtotal: Decimal
    country: str = "IT"
    coupon: str | None = None

    def shipping(self) -> Decimal:
        if self.subtotal >= FREE_SHIPPING:
            return Decimal(0)
        return SHIPPING_COST

    def discount(self) -> Decimal:
        return self.subtotal * Decimal("0.10")

    def total(self) -> Decimal:
        return self.subtotal + self.shipping() - self.discount()


def receipt(cart: Cart) -> str:
    lines = [
        "Order summary",
        f"Items: {cart.subtotal:.2f}",
        f"Shipping: {cart.shipping():.2f}",
        f"Discount: {cart.discount():.2f}",
        f"Total: {cart.total():.2f} {CURRENCY}",
    ]
    return "\n".join(lines)
