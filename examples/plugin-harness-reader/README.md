# Plugin Wasm: `harness-reader`

A test plugin for the development harness (`scripts/harness/`): it answers its webhook with the reply
of `read_orders` or `read_products`. It hands store data to whoever calls the webhook, so it is for
the throwaway harness store only. Never install it in a real store.

Build with `scripts/harness/plugins/build.sh` (Docker). It writes three packages:
`harness-reader.oxid` (reads orders and products), `harness-reader-carts.oxid` (a newer version that
also asks for carts) and `harness-reader-denied.oxid` (imports `read_orders` without asking for it,
so the core refuses it).
