# Plugin Wasm: `harness-cart-reader`

A fake integration plugin for the development harness (`scripts/harness/`). It shows in the customer
panel of the Admin what `read_carts` and `read_customer_cart` return. It is for tests only: do not
install it in a real store.

Build with `scripts/harness/plugins/build.sh` (Docker), which writes `scripts/harness/.build/harness-cart-reader.oxid`.
