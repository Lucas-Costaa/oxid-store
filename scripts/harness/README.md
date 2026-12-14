# Development harness

One command gives you a throwaway OxidStore, filled with sample data, with fake payment and
shipping plugins, plus scenarios that check behaviour through the real API. It never touches the
dev database (`oxidstore_dev`): it creates its own `harness_<random>` database in the dev
Postgres container and drops it on `down.sh`.

## Needs

- Docker, with the dev Postgres container running (`docker compose -f docker-compose.dev.yml up -d postgres`;
  the container name is `oxidstore_postgres_dev`, override with `PG_CONTAINER`). Port 5432 must be published.
- Rust (`cargo build` of `core/`), `curl`, `jq`, `python3`.
- `admin/dist` and `storefront/dist` (the core embeds them). In a git worktree, `up.sh` links them
  from the main checkout when missing. Build output never goes into those folders.

## Commands

```bash
scripts/harness/plugins/build.sh        # fake plugin packages -> scripts/harness/.build/*.oxid (Docker, optional)
scripts/harness/up.sh                   # build the core, new database, free port, wait for /_health
scripts/harness/seed.sh                 # sample data through the API
scripts/harness/scenarios/run-all.sh    # all scenarios (or run one file)
scripts/harness/down.sh                 # stop the core by its PID, drop the database, remove the temp folder
```

`up.sh` options: `HARNESS_SKIP_BUILD=1` (use the binary already built), `HARNESS_ENV=development`
(default is `production`, which is a store with no plugin and no `pix-mock`; development adds the
built-in `pix-mock` payment).

What `up.sh` does: creates the database with `psql` through `docker exec` (the container's own
variables, so no password is typed or printed); starts `oxidstore-cli start` with `APP_PORT`,
`DATABASE_URL`, an isolated `STORAGE_PATH` in a temp folder, a `JWT_SECRET` and `ENCRYPTION_KEY`
made for this run, and `ADMIN_LOGIN_CODE=off`; creates the first admin with the project's
`create_admin` task. The state (PID, database name, admin login) lives in the temp folder
`/tmp/oxid-harness.*` (mode 700); `scripts/harness/.build/current` points to it.

## Helpers (`lib.sh`)

Source it from a bash script, then `harness_load` and `admin_login`.

| Helper | What it does |
| :--- | :--- |
| `api METHOD PATH [JSON]` | Calls the core with `$API_TOKEN`. Sets `STATUS` and `BODY`; `HARNESS_VERBOSE=1` prints them. |
| `api_as TOKEN METHOD PATH [JSON]` | Same, with another token (`""` for none). |
| `jqb FILTER` | `jq` on `$BODY`. |
| `mk_product`, `mk_customer`, `mk_cart`, `checkout_body` | Sample data and a cart/checkout in one line. |
| `install_plugin FILE SLUG [CONFIG]`, `remove_all_plugins` | Plugin install, config and toggle through the Admin API. |
| `pass`, `fail`, `skip`, `expect_status`, `expect_jq`, `finish` | `PASS:`/`FAIL:`/`SKIP:` lines; `finish` exits non-zero on any failure. |
| `skip_scenario MSG` | Ends a scenario with a clear `SKIP:` line (exit 0). |
| `core_has PATTERN` | Feature detection in `core/src`, so a scenario skips on a checkout without the feature. |

## Fake OpenID Connect provider

`fake-oidc/server.py` (python3 standard library plus the `openssl` command) is a tiny provider with
discovery, `/authorize` (approves at once as the test user the scenario picks), `/token` (checks the
PKCE verifier and the client secret), `/jwks` (a generated RSA key) and RS256 `id_token`s. `up.sh`
starts it when `HARNESS_ENV` is not `production` and passes its address to the core in
`SOCIAL_LOGIN_TEST_OIDC_URL`, which the core reads only outside production. `down.sh` stops it.

## Fake plugins

Sources are in `examples/plugin-harness-payment/`, `examples/plugin-harness-shipping/` and
`examples/plugin-harness-reader/`, built
with the toolchain of `docs/PLUGINS_GUIDE.md` (Rust, `extism-pdk`, `rust:1.85-slim`, wasm32). No network.

- `harness-payment`: `pix`, `boleto`, `credit_card`. Returns a `harness.invalid` payment URL. A payment
  is declined when the customer e-mail contains the `decline_trigger` setting (default `decline`).
  "Pay" an order by posting `{"external_id": "...", "status": "approved"}` to
  `/api/v1/webhooks/plugins/harness-payment`. It does not declare `supports_installments`.
- `harness-payment-installments`: the same code with `supports_installments: true` (a second manifest,
  `manifest.installments.json`, and its own slug; its webhook is `/api/v1/webhooks/plugins/harness-payment-installments`).
  Both echo what the core sent in the payment payload (`installments`, `installment_fee_cents`,
  `amount_cents`, and `installments_received`, false when the core sent no `installments`), so a
  scenario can check what the plugin really received. Install one or the other, not both.
- `harness-outbound` (`examples/plugin-harness-outbound/`): an `integration` plugin with `read` that calls the URL sent to its webhook; packaged also as `-v2`, `-v3` and `-wildcard`.
- `harness-erp` (`examples/plugin-harness-erp/`): a fake ERP, an `integration` plugin that records invoices; packaged also as `-nodata` (only `order_details`).
- `harness-reader`: an `integration` plugin that answers its webhook with the reply of `read_orders`
  or `read_products` (`examples/plugin-harness-reader/`, three manifests). For the throwaway store only.
- `harness-cart-reader` (`examples/plugin-harness-cart-reader/`): an integration plugin that shows in the customer panel what `read_carts` and
  `read_customer_cart` return.
- `harness-shipping`: setting `mode`: `ok` (two fixed rates), `fallback` (one fixed fallback rate),
  `fail` (the plugin errors, to test the checkout when shipping breaks).

## Scenarios

Each prints `PASS:`/`FAIL:`/`SKIP:` lines and exits non-zero on a failure. They create their own data
(random suffix), so they can run again.

| Scenario | Checks |
| :--- | :--- |
| `marketing-opt-in.sh` | The marketing opt-in: off by default (cookie consent does not count), signup, checkout, account page and withdrawal, a guest choice that only moves to the account once the e-mail is proven, the data export, account deletion, and `read_carts` following it (needs `harness-cart-reader`, waits a minute for the cart to be idle). Needs `HARNESS_ENV=development`. |
| `no-plugin.sh` | No plugin: payment methods empty, "price on request" keeps its price request link, a normal product goes to the cart, checkout is refused with a clear 4xx, installments only 1x. |
| `coupon-scope.sh` | A scoped coupon discounts only matching lines and is refused when none match. |
| `coupon-first-order.sh` | First-purchase coupons (signed-in and guest e-mail, a canceled order does not burn the use), the per-customer limit, old coupons unchanged, and coupon dates and buyer rules through the MCP. Needs `HARNESS_ENV=development` (pix-mock); skips otherwise. |
| `customer-isolation.sh` | A customer token gets 401 on the admin API; a customer cannot read or cancel another one's order. |
| `draft-preview.sh` | A draft is 404 on the public API; the preview link works; a bad token does not. |
| `payment-plugin.sh` | Installs the fake payment plugin through the Admin API, places an order, pays it, checks a decline. |
| `installments.sh` | Card installments: no rules; rules without a plugin; rules with a plugin without the flag; rules with the flag (options, rounding, minimum installment, minimum order, a number outside the options, order totals, what the plugin received, Pix/boleto ignore it); scoped coupon + shipping + fee. It changes the installment settings and puts them back. |
| `social-login.sh` | Sign in with Google against a fake provider: no button when not configured, the flag when on, new customer, same customer again, link by verified e-mail, refusal of an unverified e-mail, a wrong nonce, a blocked customer, a bad or reused state, a reused login code, a `return_to` off the allowlist, and the client secret never in an API response or the log. The flow part needs `HARNESS_ENV=development` (the core ignores the fake provider in production mode); in production mode only the first part runs. |
| `plugin-outbound.sh` | A plugin that reads store data reaches only the approved hosts; a host added by an update waits for approval; blocked and sent requests are logged without path or body; a failing `self_test` keeps the running version; a host pattern is refused. |
| `uploads.sh` | Upload size limits: files of 3 MB are accepted (theme, library and product images, plugin package) and files over the limit of each route get 413 with the maximum size. |
| `order-invoices.sh` | Invoices: the CPF/CNPJ setting at checkout, no document to a gateway that did not ask, `invoice_data` as its own approval, no plugin / plugin off / not approved, `record_invoice` (https only, idempotent, audit), Admin and customer views, e-mail, OAuth return, data export and account deletion (needs `harness-erp`). Needs `HARNESS_ENV=development`. |
| `plugin-read.sh` | Plugin reads: a module that imports a function it did not ask for is refused; the approval lists one grant per kind; paginated `read_orders` and `read_products` without personal data or cost; bad input; one audit entry per run; a new kind turns the plugin off until approved. |
| `shipping-plugin.sh` | Fixed rates at checkout; a failing shipping plugin must leave the checkout usable. |

A scenario that needs a feature this checkout lacks, or a plugin package that was not built, skips with the reason.

## Adding a scenario

Copy a small one, keep `. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"` at the top, end with `finish`, and add
the name to `run-all.sh`.

## In CI (not wired yet)

The harness is not part of the GitHub workflows. To run it there: start a Postgres service container
named like `PG_CONTAINER` (with `POSTGRES_USER`/`POSTGRES_PASSWORD` set and port 5432 published),
build the SPAs, then run `up.sh`, `scenarios/run-all.sh` and `down.sh` (use `if: always()` for `down.sh`).
