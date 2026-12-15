# WebAssembly Plugins Guide (`.oxid`)

**OxidStore** lets you extend payments, shipping rate calculation, and media storage without modifying or recompiling the Rust core. Each plugin runs inside an isolated **Extism (WebAssembly)** sandbox and can be authored in any language that compiles to Wasm with an Extism PDK (Rust, Go, TypeScript, Zig, etc.).

See a complete, production-ready example in [`examples/plugin-s3-storage/`](https://github.com/oxid-store/oxid-store/tree/main/examples/plugin-s3-storage).

---

## 1. Anatomy of an `.oxid` Package

An `.oxid` file is a standard `.zip` archive with these files at its root:

```text
my-plugin.oxid (ZIP)
├── manifest.json
├── plugin.wasm
└── AGENTS.md      (optional)
```

`AGENTS.md` (max 64 KB) tells developers and AI agents how to integrate the plugin, for example in a storefront. The Admin shows it on the plugin card. MCP tokens with the `plugins` scope can read it for active plugins as the resource `oxidstore://plugins/agents/{slug}`. It is third-party content: review it before you activate the plugin.

### Example `manifest.json`

```json
{
  "slug": "s3-storage",
  "category": "storage",
  "min_oxidstore_version": "0.0.3-alpha",
  "name": "S3 / R2 / MinIO Storage",
  "version": "0.1.0",
  "type": "storage",
  "description": "Stores media assets in any S3-compatible bucket (AWS S3, Cloudflare R2, MinIO, RustFS).",
  "permissions": ["s3.amazonaws.com"],
  "config_schema": [
    { "key": "endpoint", "label": "S3 Endpoint", "type": "text", "required": true },
    { "key": "bucket", "label": "Bucket", "type": "text", "required": true },
    { "key": "region", "label": "Region", "type": "text", "required": true },
    { "key": "access_key_id", "label": "Access Key ID", "type": "text", "required": true },
    { "key": "secret_access_key", "label": "Secret Access Key", "type": "secret", "required": true },
    { "key": "public_base_url", "label": "Public Base URL", "type": "text", "required": true }
  ]
}
```

> **Security:** Every saved plugin configuration is encrypted at rest in PostgreSQL using **AES-256-GCM**.
> For `storage` plugins, the host extracted from `config.endpoint` is automatically added to the Extism sandbox allowed hosts so self-hosted MinIO/RustFS endpoints work seamlessly.

---

## 2. Plugin Types (`type`)

### `storage` — Media Storage
Exported Wasm functions:
- `upload_object(input_json) -> output_json`
  - **Input:** `{ "key": "products/...", "content_type": "image/webp", "data_base64": "...", "config": { ... } }`
  - **Output:** `{ "key": "...", "url": "https://cdn.example.com/..." }`
- `delete_object(input_json) -> output_json`
  - **Input:** `{ "key": "...", "config": { ... } }`
  - **Output:** `{ "deleted": true }`

### `payment` — Payment Gateways
Exported Wasm functions:
- `create_payment(input_json) -> output_json` — creates a charge and returns `external_id`, `status`, and the `payload` rendered on the checkout screen.
- `handle_webhook(input_json) -> output_json` — validates and translates incoming webhooks at `POST /api/v1/webhooks/plugins/{slug}` into an `action`: `mark_paid`, `mark_canceled`, `refunded` (the gateway returned the money, for example a refund made in its own panel: the core records a completed refund for what is left of the order), `chargeback_opened` (the customer disputed the charge: the core records a pending refund for the owner to close when the dispute ends) or `ignore`. The core ignores a notice that changes nothing, so a repeated one is safe.

`create_payment` receives `{ "order": { "order_id", "order_number", "total_cents", "currency",
"customer_email", "customer_name", "customer_document", "payment_method", "today" }, "config" }`.
`today` is `YYYY-MM-DD` (a plugin has no clock), for due dates.

Two optional fields in the manifest tell the checkout what to ask the customer:

- `"payment_methods": ["pix", "boleto", "credit_card"]`: the ways to pay the plugin offers. The
  checkout shows them, and the choice arrives as `order.payment_method`. Without the field the plugin
  has a single way to pay and `payment_method` is `null`.
- `"requires_document": true`: the gateway needs the payer's name and CPF or CNPJ. The core checks the
  digits and sends `customer_name` and `customer_document` (digits only); without the field both are
  `null`. They are personal data: do not log them. They are erased with the customer's account.

- `"card_form": { "when": { "setting": "card_checkout", "equals": "own_form" } }`: the plugin can take the
  card typed in the checkout instead of sending the customer to the gateway's page. It needs
  `credit_card` in `payment_methods`. `when` ties the form to a `select` field of `config_schema`, so
  the owner chooses; without `when` the form is always on. With the form on, a `credit_card` payment
  arrives with `order.card` (`holder_name`, `number`, `expiry_month` as `MM`, `expiry_year` as
  `YYYY`, `cvv`), checked by the core, plus `order.remote_ip` (the customer's address, which some
  gateways ask for) and `order.payer_address` (`zip`, `number`, `phone`). **Never store, log or return
  the card**, not even part of it: it is present only during `create_payment`. Keep the token the
  gateway returns, never the card. The core refuses a card for a plugin without the form.
- **Subscriptions with a saved card:** when the customer agrees, the card payment arrives with
  `order.save_card: true`. Return the gateway's token as `card_token`, next to `payload` (never inside
  it: the customer sees the payload). The core keeps it encrypted and, a day before each renewal,
  calls `create_payment` with `order.card_token`, no `card`, and the `remote_ip` the customer agreed
  from. It tries once; after a refusal the customer pays from the order page. Without a token,
  renewals stay manual.

- **Card fields of the gateway (`card_token_form`):** `"card_token_form": { "provider": "mercadopago",
  "public_key_setting": "public_key" }`: the checkout loads that provider's script, the card is typed in
  its own frames and a `credit_card` payment arrives with `order.gateway_card` (`token`, one use, and
  `brand`). The card never reaches the store. Only providers the storefront knows are accepted (today
  `mercadopago`); the public key setting cannot be a secret. Do not declare `card_form` with it. With
  `"requires_address": true`, `order.payer_address` also carries `street`, `district`, `city` and
  `state` from the delivery address. Saved cards are not offered with this form yet. Needs
  OxidStore 0.0.19-beta.
- **Card installments (parcelamento):** the owner sets the rules in the Admin (ranges of installments
  with a fee for the customer); the core checks the number the customer chose and works out every
  amount. A `credit_card` payment arrives with `order.installments` (1 = in full; missing in older
  cores, treat as 1) and `order.installment_fee_cents`. `order.total_cents` is the amount to charge:
  it **already includes the fee**, so charge it as is, split in `order.installments`. Never add or
  recompute a fee. For other payment methods `installments` is always 1. The order total stored by
  the store includes the fee, so refunds, reports and the dashboard match what was charged.
- `"supports_installments": true`: the plugin splits a card charge into `order.installments`. **The
  core offers installments only when an active payment plugin that has `credit_card` declares this.**
  Without it the storefront shows 1x only, the Admin warns the owner, and the core refuses
  `installments` above 1 on checkout and on `POST /orders/{id}/pay` (400), so a customer never pays a
  fee for a split the plugin would ignore. Declare it only if the plugin really charges the card in
  `order.installments` parts for `order.total_cents`, and keep reading `order.installments` as 1 when
  it is missing. It needs `credit_card` in `payment_methods` and only fits `payment` plugins (the
  package is refused otherwise). Cores that do not know the field ignore it and never send
  installments, so the plugin keeps working there.

Optional export:

- `refund_payment(input_json) -> output_json` — returns money for an order paid through the plugin.
  - **Input:** `{ "refund_id": "uuid", "payment_external_id": "...", "order_number": "...", "amount_cents": 1500, "installments": 1, "order_total_cents": 9990, "currency": "BRL", "config": { ... } }`
    (`installments` and `order_total_cents` are for gateways that refund a card plan as a whole; older
    cores do not send them.)
  - **Output:** `{ "status": "completed" | "pending" | "failed", "external_id": "...", "error": "..." }`
  - Send `refund_id` to the gateway as the idempotency key.
  - If the call fails or gives no valid answer, the refund stays **pending** and the amount stays
    reserved. The store owner checks the gateway and closes it by hand. It is never retried
    automatically.
  - Without this export the store owner refunds in the gateway and records a manual refund.

### `shipping` — Shipping Rates
Exported Wasm functions:
- `calculate_rates(input_json) -> output_json` — receives origin/destination ZIP, item dimensions/weights, and `config`, returning available shipping options priced in integer cents (`price_cents`) with delivery estimates.

---

### `address` — Postal Code Lookup
Exported Wasm function:
- `lookup_address(input_json) -> output_json`
  - **Input:** `{ "zip": "01310-100", "config": { ... } }`
  - **Output:** `{ "zip", "street", "complement", "neighborhood", "city", "state" }`, or `null` when not found.

Public route: `GET /api/v1/storefront/address/{zip}`. The most recently updated active `address` plugin answers.

---

### `email` — E-mail Delivery

Use it for vendor APIs (Amazon SES, Resend, SendGrid, ...). Plain SMTP needs no plugin. The most
recently updated active `email` plugin replaces SMTP.

- `send_email(input_json) -> output_json`
- Input: `{ "to", "subject", "text", "html", "from_email", "from_name", "amz_date", "date_stamp", "config" }`.
  `text` is always there. `html` is the same message with the store's logo and color; send both when
  the provider allows, and fall back to `text` when `html` is missing (older cores do not send it).
  `from_email` and `from_name` are the sender set in the Admin and may be `null`. A plugin has no
  clock: `amz_date` (`20260101T120000Z`) and `date_stamp` (`20260101`) give the time for requests
  that must be signed, like Amazon SES.
- Output: `{ "ok": true }`, or `{ "ok": false, "error": "reason" }`.

Declare the API host in `permissions`. Messages can contain sign-in codes and password reset links:
never log the input.

---

### `ai` — AI Providers

Connects the Admin to an AI provider using the store owner's own account. The most recently updated
active `ai` plugin answers.

The core always makes the request to the provider, never the browser. Keep the owner's API key as a
secret field in `config_schema` (`"type": "secret"` or `"secret": true`): it is stored encrypted at
rest and is never returned to the browser.

If the plugin exposes an `endpoint` field in `config_schema`, the core automatically extracts its
host and adds it to the Extism sandbox allowed hosts, so OpenAI-compatible servers (including local
models) work without changing the manifest.

A `chat` call may run for up to 120 seconds; other plugin calls stop after 10 seconds.

Exported Wasm function:

- `chat(input_json) -> output_json`

**Input example:**

```json
{
  "config": {
    "api_key": "sk-...",
    "model": "gpt-4o-mini",
    "endpoint": "https://api.openai.com/v1"
  },
  "system": "You are a helpful store assistant.",
  "messages": [
    { "role": "user", "content": "How many orders do we have?" }
  ],
  "tools": [
    {
      "name": "get_dashboard_stats",
      "description": "Returns current store metrics.",
      "input_schema": { "type": "object", "properties": {} }
    }
  ],
  "max_tokens": 1024
}
```

An assistant message may also carry `provider_data`: anything the provider needs back on later
turns (for example its original content blocks). The core and the Admin keep it and send it back
unchanged. A `chat` answer is also expected to fit `max_tokens`, 16000 in the Admin chat.

Each entry in `messages` has `role` (`"user"`, `"assistant"`, or `"tool"`), `content`, optional
`tool_calls` (only on `"assistant"` messages), and optional `tool_call_id` (only on `"tool"`
messages).

**Output example (tool call):**

```json
{
  "message": {
    "role": "assistant",
    "content": "",
    "tool_calls": [
      {
        "id": "call_1",
        "name": "get_dashboard_stats",
        "arguments": {}
      }
    ]
  },
  "stop": "tool_use",
  "usage": {
    "input_tokens": 142,
    "output_tokens": 28
  }
}
```

**Output example (final reply):**

```json
{
  "message": {
    "role": "assistant",
    "content": "You have 12 orders."
  },
  "stop": "end",
  "usage": {
    "input_tokens": 210,
    "output_tokens": 14
  }
}
```

`stop` must be `"end"`, `"tool_use"`, or `"max_tokens"`. When the provider rejects or fails the
request, return `{ "error": "clear reason" }`; the core turns it into a readable error. Never log
the API key or customer data.

---

### `integration` — ERPs, Carriers, CRMs and Automations

Reacts to the store and asks it to make a limited set of changes. It never touches the database.
Example: [`examples/plugin-hello-integration/`](https://github.com/oxid-store/oxid-store/tree/main/examples/plugin-hello-integration).

```json
{
  "type": "integration",
  "permissions": ["api.carrier.example"],
  "integration": {
    "events": ["order.paid", "return.updated"],
    "webhooks": true,
    "schedule_minutes": 30,
    "actions": ["upsert_shipment", "update_return"],
    "order_details": true,
    "invoice_data": false
  }
}
```

| Field | Meaning |
| :--- | :--- |
| `events` | [Domain events](./WEBHOOKS_GUIDE.md) delivered to `on_event`. `*` means all. |
| `webhooks` | Accepts inbound calls in `on_webhook`. |
| `schedule_minutes` | Calls `on_schedule` at this interval (5 to 10080). |
| `actions` | The only actions the plugin may return. |
| `order_details` | Adds the order, with customer e-mail and shipping address, to events about an order. |
| `invoice_data` | Adds `invoice_data` to events about an order: everything an invoice needs, including the CPF or CNPJ. A grant of its own. |
| `oauth_callback` | The webhook address also answers `GET`, for the return of an OAuth authorization. Needs `webhooks`. |

Export one function for each feature you declare. The store owner reviews events, actions and data
access when installing, and again when an update asks for more.

- `on_event`
  - **Input:** `{ "event": { "id", "type", "created_at", "entity_type", "entity_id", "data" }, "order": { ... }, "config": { ... } }`
  - **Output:** `{ "ok": true, "actions": [ ... ] }`. With `"ok": false` and `"error"` the event is
    retried up to 5 times with growing delays. An optional `"note"` (up to 500 characters, no personal
    data) is shown with the event in the plugin page of the Admin.
  - Delivery is **at least once**. Make your actions safe to repeat.
- `on_webhook`, called by `POST /api/v1/webhooks/plugins/{slug}`
  - **Input:** `{ "headers": { ... }, "query": { ... }, "body": "raw text", "config": { ... } }`
  - **Output:** `{ "ok": true, "status": 200, "response": { ... }, "actions": [ ... ] }`
  - The address is public. **Verify the sender** (signature or secret) and answer
    `{ "ok": false, "status": 401 }` when it does not match. No action runs then.
- `on_schedule`
  - **Input:** `{ "now": "RFC 3339", "last_run_at": "RFC 3339 or null", "config": { ... } }`
  - **Output:** `{ "actions": [ ... ] }`

Actions (at most 50 per call; each is validated and written to the audit log):

| `type` | Fields | Effect |
| :--- | :--- | :--- |
| `upsert_shipment` | `order_id`, `carrier`, `tracking_code?`, `tracking_url?`, `status?`, `external_id?` | Creates a shipment or updates the one with the same `external_id` or tracking code. `shipped` and `delivered` move the order. |
| `update_return` | `return_id`, `return_code?`, `return_url?`, `status?` | Adds reverse logistics data. The only status a plugin can set is `received`. |
| `set_order_external_id` | `order_id`, `external_id` | Stores the id of the order in your system. |
| `set_variant_stock` | `sku`, `stock_quantity` | Sets the physical stock. |
| `upsert_product` | `sku`, `title?`, `parent_sku?`, `variant_title?`, `price_cents?`, `cost_cents?`, `ncm?`, `gtin?`, `weight_grams?`, `length_cm?`, `width_cm?`, `height_cm?` | Known SKU: updates price, cost, GTIN, weight, size and the product's NCM; titles, description and status stay as the store has them. Unknown SKU (needs `price_cents`): joins the product of its `parent_sku`, with no stock yet; otherwise creates a **draft** product (needs `title`). A price of zero is refused; a measure of zero is ignored. |
| `record_invoice` | `order_id`, `status`, `number?`, `series?`, `access_key?`, `danfe_url?`, `xml_url?` | Records the invoice of the order (see below). |

There is no action that moves money, approves a return or publishes a product. A new variant of a
product already published shows with it, without stock. Only `upsert_product`
changes prices, and the owner approves it like every other action. A refused action is
logged and shown with the event in the plugin page of the Admin. Each call has the same time and
memory limits as every plugin (10 seconds, 64 MB).

#### Invoices (`invoice_data` and `record_invoice`)

The store never issues invoices. The plugin takes the order to the ERP and records the invoice back.
With `invoice_data`, an event about an order carries:

```json
{
  "invoice_data": {
    "order_id": "…", "order_number": "OX-…", "status": "paid", "created_at": "…", "currency": "BRL",
    "customer": { "name": "…", "email": "…", "document": "52998224725" },
    "shipping_address": { "recipient_name": "…", "phone": "…", "street": "…", "number": "…",
      "complement": "…", "neighborhood": "…", "city": "…", "state": "…", "zip": "…", "country": "…" },
    "payment_method": "pix", "installments": 1, "installment_fee_cents": 0,
    "subtotal_cents": 9980, "shipping_cents": 1500, "discount_cents": 0, "total_cents": 11480,
    "items": [{ "sku": "…", "title": "…", "quantity": 2, "unit_price_cents": 4990,
      "ncm": "61091000", "gtin": "7891234567895", "digital": false }],
    "invoice": null
  }
}
```

- `document` is `null` when the order has none. Turn on **Ask for CPF/CNPJ at every checkout** in the settings.
- A plugin approved with `order_details` only never starts receiving the document: the update that asks for `invoice_data` stays off until the owner approves it.
- A plugin with `invoice_data` reaches only the hosts the owner approved, and cannot use patterns such as `*.example.com`.
- `record_invoice`: `status` is `pending`, `authorized`, `rejected` or `canceled`. `authorized` needs `number` and `access_key` (44 characters). Links must be `https://`. A field left out keeps the saved value and an empty text clears it; a different `number` or `access_key` is another invoice and starts blank. Sending the same data again changes nothing. An authorized or canceled invoice never goes back to pending. The customer sees the invoice and gets an e-mail when it is authorized.

#### OAuth authorization (`oauth_callback`)

Register `https://YOUR-STORE/api/v1/webhooks/plugins/{slug}` as the redirect URL in the service. The
browser's return reaches `on_webhook` with `"method": "GET"` and the parameters in `query` (normal
calls have `"method": "POST"`). The address is public: **check `state`** against a value only the
owner knows before exchanging the code. Actions returned to a `GET` are ignored. Keep tokens in
storage keys that start with `secret:`: they are encrypted in the database.

## 3. Compiling the Example Plugin (Rust + Docker)

You can compile `examples/plugin-s3-storage/` without installing Rust on your host:

```bash
docker run --rm \
  -v "$(pwd)/examples/plugin-s3-storage:/work" \
  -w /work \
  rust:1.85-slim bash -c "
    rustup target add wasm32-unknown-unknown &&
    cargo build --release --target wasm32-unknown-unknown
  "

cd examples/plugin-s3-storage
cp target/wasm32-unknown-unknown/release/plugin_s3_storage.wasm plugin.wasm
zip -j s3-storage.oxid manifest.json plugin.wasm
```

## Plugin Storage (`integration` plugins)

An `integration` plugin can keep its own data (a work queue, a cursor, a cache) without touching the
database. Ask for it in `manifest.json`; the store owner reviews it when installing and when an
update adds it:

```json
{ "capabilities": { "storage": { "max_kb": 512 } } }
```

`max_kb` is the plugin's quota (default 1024, at most 10240). The core adds four host functions in
the default `extism:host/user` namespace. Inputs and outputs are text, and every reply is JSON with
`"ok": true` or `"ok": false` and an `"error"`:

| Function | Input | Reply |
| :--- | :--- | :--- |
| `store_get` | the key | `{"ok": true, "value": ...}` (`null` if missing) |
| `store_set` | `{"key": "...", "value": ...}` | `{"ok": true}` |
| `store_delete` | the key | `{"ok": true, "removed": true}` |
| `store_list` | a key prefix, or empty | `{"ok": true, "items": [{"key", "value"}]}` (first 200) |

```rust
#[host_fn]
extern "ExtismHost" {
    fn store_get(key: String) -> String;
    fn store_set(body: String) -> String;
}
```

- Keys have 1 to 120 characters: letters, digits and `: _ . - /`. A value is at most 64 KB and a
  plugin holds at most 2000 keys, inside its quota.
- A run makes at most 500 storage calls. Over a limit, the reply is `"ok": false`, not a crash.
- Data belongs to the plugin and is never visible to another plugin. It is deleted with the plugin.
- Each run that writes adds one line to the Audit Log (`plugin_data.write`, with the write count).
- Only `integration` plugins can use it. Without the capability the functions do not exist, so a
  module that imports them fails to load.

A working example that runs each case (read, write, list, delete and the limits) is
[`oxid-store-plugin-storage-demo`](https://github.com/oxid-store/oxid-store-plugin-storage-demo).

### Changing the format of your data (`data_version`)

When a new version stores its data differently, raise `data_version` in the manifest (it is `1` when
absent) and export `migrate`. It needs `capabilities.storage`.

```json
{ "version": "1.1.0", "data_version": 2, "capabilities": { "storage": { "max_kb": 256 } } }
```

- `migrate`
  - **Input:** `{ "from": 1, "to": 2, "config": { ... } }`
  - **Output:** `{ "ok": true }`, or `{ "ok": false, "error": "reason" }`. Use the same `store_*`
    functions to read and write your data.
- On an update that raises `data_version`, the core copies the plugin's data, puts the new files in
  use and calls `migrate`. If it fails, the data and the files of the previous version come back
  and the update is refused with your reason. Nothing is half done.
- A fresh install does not call `migrate`: create data in the newest format from the start.
- Going back to a version with an older `data_version` is only possible from the Versions tab, with
  the copy taken before the update, and it replaces the current data after the owner confirms.
- The core keeps the three most recent copies. Expand first and remove later: keep reading the old
  format for one version so a rollback does not lose data.

## Reading Store Data (`integration` plugins)

A plugin never gets SQL or a database connection. It asks for a **read capability** in the
manifest, the store owner approves it on install, and the core exposes a host function that returns
a ready-made view of the data.

```json
"capabilities": { "read": ["orders", "products"] }
```

| Resource | Host function | What it returns |
| :--- | :--- | :--- |
| `carts` | `read_carts` | Abandoned carts of customers who opted in to marketing |
| `orders` | `read_orders` | Orders and their items, without personal data |
| `products` | `read_products` | Products and variants, drafts included, without cost |

Declare only the kinds you use: a module that imports the function of a kind it did not declare is
refused.

`read_carts` takes `{"idle_minutes": 60, "limit": 50}` (both optional; 1 to 43200 minutes and 1 to
100 carts) and returns `{"ok": true, "carts": [...]}`. Each cart has `cart_id`, `customer` (`id`,
`name`, `email`), `currency`, `last_activity_at`, `subtotal_cents` and `items` (`sku`, `product`,
`variant`, `quantity`, `unit_price_cents`), newest activity first.

### `read_orders` and `read_products`

Both take `{"limit": 50, "cursor": "..."}` (both optional; 1 to 100 records) and return
`{"ok": true, "orders": [...], "next_cursor": "...", "has_more": false}` (`products` for
`read_products`), oldest first. A page also closes early when its records pass 256 KB, so trust
`has_more`, not the number of records.

- `next_cursor` is the position after the last record you got. Keep it (for example with
  `store_set`) and send it next time to get only newer records. When there is nothing new, you get the
  same cursor back. Treat it as an opaque string.
- The order is the creation date, so a change to an old record does not show up again. For order
  changes, subscribe to the `order.*` events. A record saved at the very moment you read can be
  missed: walk from the start from time to time if you need every record.
- An order has `order_id`, `order_number`, `status`, `customer_id` (null for guests),
  `payment_method`, `subtotal_cents`, `shipping_cents`, `discount_cents`, `installment_fee_cents`,
  `total_cents`, `created_at`, `updated_at`, `item_count` and `items` (at most 200: `variant_id`,
  `product_id`, `sku`, `title`, `quantity`, `unit_price_cents`). It has **no** name, e-mail, address,
  document, coupon code or payment data. If you need the address for an order you are told about, use
  `order_details` on events, which the owner approves on its own.
- A product has `product_id`, `title`, `slug`, `brand`, `status`, `product_type`, `price_on_request`,
  `created_at`, `updated_at`, `variant_count` and `variants` (at most 200: `variant_id`, `sku`,
  `title`, `gtin`, `price_cents`, `compare_at_price_cents`, `stock_quantity`). Cost is never included.
- All amounts are integer cents.

```rust
#[host_fn]
extern "ExtismHost" {
    fn read_orders(input: String) -> String;
}
```

### Rules

The core applies them, not the plugin.

For `read_carts`:

- Only customers with the **marketing opt-in of their account** turned on. It is off by default; the
  customer turns it on at signup, checkout or on the account page, and can withdraw it at any time.
  The cookie choice does not count. A box ticked by a guest counts only after the e-mail is proven.
  Signup with a password does not verify the e-mail: if your plugin sends messages, include a way to
  stop receiving them.
- Only active customer accounts with items in the cart. Deleted accounts never appear.

For every kind:

- Reading counts toward the same limit of 500 host calls per run as storage.
- Each kind is its own grant (`capability:read:carts`, `capability:read:orders`,
  `capability:read:products`), listed in plain words on the approval screen. An update that adds one
  needs a new approval and turns the plugin off until it gets it.
- Each run that reads gets one Audit Log entry (`plugin_data.read`) with the number of records of each
  kind.

Read access plus an external host in `permissions` lets a plugin send this data out. The owner sees
both grants together, so approve them only for a plugin you trust.

## Outbound Requests

The core makes every HTTP request a plugin asks for (the usual `http::request` of the PDK; nothing
changes in your code) and applies these rules:

- Only hosts in `permissions` (and, for `storage`, `email` and `ai` plugins, the host of
  `config.endpoint`). Cloud metadata addresses are always refused.
- A redirect is followed only to an allowed host. A `307` or `308` of a request with a body is not
  followed: your plugin receives that response.
- A plugin with `capabilities.read` reaches only hosts the owner approved. Turning the plugin on
  approves the hosts in its manifest, and an update that adds a host turns it off until the owner
  turns it on again. Such a plugin must name each host: patterns like `*.example.com` are refused.
- Each request is logged with host, port, method, function, sizes, HTTP status and whether it was
  sent, blocked or failed. Paths, query strings, headers and bodies are never logged. The owner sees
  it on the plugin's page, in `GET /api/v1/admin/plugins/{slug}/outbound` and in the MCP tool
  `list_plugin_outbound`. Entries are kept for 90 days.

### Testing a new version before it replaces the running one (`self_test`)

Export `self_test` to check yourself before an update takes over. When the plugin is on and its
required settings are filled, the core calls it in the new package, before writing anything, with
`{"config": {...}}`. Answer `{"ok": true}`. Any other answer (`{"ok": false, "error": "..."}`), an
error or a timeout (10 seconds) refuses the update and the running version stays.

- Do not charge, send or create anything: use a read-only call, such as checking the API key.
- Store data and plugin storage are not available: `store_*` and `read_*` answer with an error.
- The network reaches only hosts the running version already uses. A host that the update adds is not
  approved yet, so do not call it here.
- A plugin without `self_test` is checked only for the functions it must export, as before.

## Writing a Plugin the Owner Can Trust

The owner approves your plugin from a review screen. It lists, in plain words, what the plugin can
see, what it can keep, where it shows up in the Admin, and which outside hosts it may contact. When
a plugin both **reads customer data** and is **allowed an outside host**, the screen shows a warning,
because that combination is how data can leave the store. Write your manifest so the review is short
and honest.

- **Ask for the least.** Request only the events, actions, `read` resources and hosts you use today.
  Every extra grant is a line the owner has to read, and an update that adds one needs a new
  approval and turns the plugin off until it gets it.
- **Do not ask for a host you do not need.** A plugin that reads data and has no host cannot send it
  out, and the review says so. If you need a host, name only that host.
- **Expand first, remove later.** Add a new field or format while still reading the old one, and
  drop the old one in a later version. Keep `data_version` low: raise it only when the stored format
  really changes, and make `migrate` safe to run again.
- **Keep the plugin's own data small and removable.** Delete a customer's entries when you receive
  `customer.deleted`, and drop entries you no longer need, so a store owner can answer a privacy
  request without asking you.
- **Never log what you read or the config.** Messages can hold sign-in codes, and cart data holds
  names and e-mails.
- **Respect the opt-in.** `read_carts` only returns customers who opted in, so do not keep their
  addresses to contact them later: the choice can be withdrawn. `read_customer_cart` returns every
  cart and a `marketing_consent` flag: do not contact or export a customer when it is `false`.
- **Say it in the README.** List each grant and why you need it, so the owner can compare it with
  what the review screen shows.

## When No Plugin Is Installed

A new store has no plugin at all, and a store can run without some types on purpose: a catalog where
every product is "price on request" never needs a payment plugin. So every core feature that
leans on a plugin has to be designed for the day the plugin is missing, off or older than the core.
Write down the answer to these questions before you write the feature:

1. **What does the shopper see with no plugin?** The option or screen is hidden, not broken. No
   empty payment step, no shipping line with no price, no card form with nothing behind it.
2. **What is the default?** The new behaviour starts off. With no setting filled in, the store
   behaves as it did before the feature existed (for example, no installment rule means the card is
   charged in one payment).
3. **Does the plugin say it supports the feature?** When a feature needs the plugin to do its part
   (installments need the gateway to split the charge), the manifest declares it and the core offers
   the feature only when the active plugin declares it. A plugin that is older, or from another
   author, must never make the shopper pay for something it will not deliver. The core ignores
   manifest fields it does not know, so a new field does not break an older core.
4. **What does the owner see?** The Admin says why the option is unavailable ("the active payment
   plugin does not split card payments") instead of hiding it without a word.
5. **What if the plugin fails at run time?** A shipping plugin that fails must leave the checkout
   usable (the plugin returns its fixed fallback, or the core shows no rate and says so), and a
   payment plugin that fails must never leave an order marked as paid.

Test the feature in these states: no plugin of that type, plugin off, plugin without the new
manifest field, and plugin with it.

## Settings, Secrets and Testing

- `description` (optional, in `manifest.json`) is shown on the plugin page.
- Fields with `"secret": true` or `"type": "password"` are never returned by the Admin API or MCP. They come back as `••••••••`; sending the mask keeps the saved value.
- A plugin with an empty `required` field cannot be activated.
- The Admin **Test** tab runs `address`, `shipping`, `email`, and `ai` plugins with the saved settings.

## 4. Installing via Admin

1. Open **Admin → Plugins** (`/admin/plugins`).
2. Choose your `.oxid` package and review it: permissions, required functions, SHA-256 and `AGENTS.md`. Nothing is written until you confirm. A package missing a required function is rejected, and an update that changes the type or adds a domain disables the plugin.
   - Start a new plugin from [`oxid-store-plugin-template`](https://github.com/oxid-store/oxid-store-plugin-template).
3. Fill in the generated configuration form from `config_schema`.
4. Toggle the plugin active — it takes effect immediately without restarting the server.

---

## 5. Categories, Versions and Rollback

| Manifest field | Rule |
| :--- | :--- |
| `version` | Required, SemVer (`1.2.0`). The same version with different content is refused. |
| `category` | `payments`, `shipping`, `address`, `storage`, `marketing`, `fiscal` or `other`. Derived from `type` when absent. |
| `min_oxidstore_version` | Optional. Older cores refuse the package. A pre-release such as `0.0.3-alpha` is older than `0.0.3`. |

- The install review says whether the package is new, an update, a downgrade or a reinstall.
- The current and previous versions are kept (5 in total) and can be restored in the **Versions** tab.
- On update or rollback, current settings win; settings that only the target version knows come back from its snapshot. A secret is dropped if the target version no longer declares it as secret.
- A change of type or new domains, or empty required settings, disables the plugin.
- Built-in providers are listed under the **Built-in** category filter.
