# Harness ERP

A fake ERP plugin for the development harness (`scripts/harness/scenarios/order-invoices.sh`). It
keeps what the core sends it on `order.paid`, records invoices and plays the return of an OAuth
authorization. It shows the stored data to anyone who calls its webhook: never install it in a real
store.

Packages: `manifest.json` (asks for `invoice_data`) and `manifest.nodata.json` (only
`order_details`, to check that the document needs a new approval). Build them with
`scripts/harness/plugins/build.sh`.
