# OxidStore — Domain Events & Outbound Webhooks Guide

OxidStore records every business state change in a transactional **domain event outbox** (`domain_events`) inside the same PostgreSQL transaction as the change itself. A background dispatcher fans events out to subscribers — starting with **outbound HTTP webhooks** — using `FOR UPDATE SKIP LOCKED`, making delivery restart-safe and safe across multiple concurrent instances.

---

## 1. Supported Events

Subscriptions can specify one or more event types, or `["*"]` to receive all domain events.

| Event | Entity Type | Trigger |
| :--- | :--- | :--- |
| `order.created` | `order` | Checkout creates a new order (`pending_payment`) |
| `order.paid` | `order` | Payment is confirmed (payment webhook or admin status change) |
| `order.status_changed` | `order` | Order status transitions to a new state |
| `order.canceled` | `order` | Order is canceled (admin, customer, payment webhook, or expired reservation) |
| `stock.changed` | `product_variant` | Variant stock or reserved quantity changes (variant create/update, reservation, payment, cancellation) |
| `product.created` | `product` | New product is created |
| `product.updated` | `product` | Product fields, status, or collections are updated |
| `product.deleted` | `product` | Product is deleted |
| `customer.created` | `customer` | New customer registers |
| `customer.deleted` | `customer` | Personal data of a customer is erased. `data` is `{ "id" }`: delete your copies. |
| `shipment.updated` | `shipment` | A shipment is created or changed. `data`: `order_id`, `order_number`, `carrier`, `tracking_code`, `tracking_url`, `status`. |
| `return.requested` | `return` | A return is opened. `data`: `order_id`, `order_number`, `status`, `return_code`, `restocked`. |
| `return.updated` | `return` | A return is approved, rejected, received, canceled or changed. Same `data`. |
| `refund.updated` | `refund` | A refund is recorded or closed. `data`: `order_id`, `return_id`, `amount_cents`, `method`, `status`. |
| `invoice.updated` | `invoice` | The invoice of an order is recorded or changed. `data`: `order_id`, `order_number`, `status`, `number`, `series`, `became_authorized`. No key or links: read the order. |
| `webhook.test` | `webhook_subscription` | Synthetic test event sent via the Admin UI or `POST /api/v1/admin/webhooks/{id}/test` |

> **Money Rule:** Every monetary value in event payloads (`subtotal_cents`, `shipping_cents`, `discount_cents`, `total_cents`, `unit_price_cents`) is an integer in cents (`i64`).

> **Sensitive Data Policy:** Payloads never contain password hashes, session tokens, API keys, or signing secrets. Both payload builders and a recursive sanitizer strip sensitive keys before persistence and delivery.

---

## 2. Request Headers

Every outbound webhook is an HTTP `POST` request with `Content-Type: application/json` and the following headers:

| Header | Description |
| :--- | :--- |
| `X-OxidStore-Event` | Event name (e.g., `order.created`, `webhook.test`) |
| `X-OxidStore-Event-Id` | Stable UUID of the domain event — use this as your **idempotency key** |
| `X-OxidStore-Delivery-Id` | UUID of this delivery record |
| `X-OxidStore-Timestamp` | Unix timestamp (seconds, UTC) when the request was signed |
| `X-OxidStore-Signature` | Signature in the format `t=<timestamp>,v1=<hmac_sha256_hex>` |

---

## 3. Payload Examples

All deliveries share a standard JSON envelope whose top-level `id` matches `X-OxidStore-Event-Id`:

### `order.created`

```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "type": "order.created",
  "entity_type": "order",
  "entity_id": "7c9e6679-7425-40de-944b-e07fc1f90ae7",
  "created_at": "2026-12-03T18:55:00+00:00",
  "data": {
    "id": "7c9e6679-7425-40de-944b-e07fc1f90ae7",
    "order_number": "OX-20261203-A1B2C3",
    "customer_id": "3fa85f64-5717-4562-b3fc-2c963f66afa6",
    "status": "pending_payment",
    "subtotal_cents": 12990,
    "shipping_cents": 1500,
    "discount_cents": 1000,
    "discount_code": "WELCOME10",
    "total_cents": 13490,
    "currency": "BRL",
    "payment_plugin_id": "pix-mock",
    "items": [
      {
        "variant_id": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d",
        "sku": "TSHIRT-BLK-M",
        "title": "Oxid Tee - Black / M",
        "quantity": 1,
        "unit_price_cents": 12990
      }
    ],
    "created_at": "2026-12-03T18:55:00+00:00"
  }
}
```

### `order.paid`

```json
{
  "id": "6f9619ff-8b86-d011-b42d-00cf4fc964ff",
  "type": "order.paid",
  "entity_type": "order",
  "entity_id": "7c9e6679-7425-40de-944b-e07fc1f90ae7",
  "created_at": "2026-12-03T18:57:12+00:00",
  "data": {
    "id": "7c9e6679-7425-40de-944b-e07fc1f90ae7",
    "order_number": "OX-20261203-A1B2C3",
    "customer_id": "3fa85f64-5717-4562-b3fc-2c963f66afa6",
    "status": "paid",
    "subtotal_cents": 12990,
    "shipping_cents": 1500,
    "discount_cents": 1000,
    "total_cents": 13490,
    "payment_plugin_id": "pix-mock",
    "paid_at": "2026-12-03T18:57:12+00:00"
  }
}
```

### `stock.changed`

```json
{
  "id": "c56a4180-65aa-42ec-a945-5fd21dec0538",
  "type": "stock.changed",
  "entity_type": "product_variant",
  "entity_id": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d",
  "created_at": "2026-12-03T18:55:00+00:00",
  "data": {
    "variant_id": "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d",
    "product_id": "11111111-2222-3333-4444-555555555555",
    "sku": "TSHIRT-BLK-M",
    "previous_stock_quantity": 20,
    "stock_quantity": 20,
    "previous_reserved_quantity": 0,
    "reserved_quantity": 1,
    "available_stock": 19,
    "reason": "order_reserved",
    "order_id": "7c9e6679-7425-40de-944b-e07fc1f90ae7"
  }
}
```

### `customer.created`

```json
{
  "id": "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11",
  "type": "customer.created",
  "entity_type": "customer",
  "entity_id": "3fa85f64-5717-4562-b3fc-2c963f66afa6",
  "created_at": "2026-12-03T18:50:00+00:00",
  "data": {
    "id": "3fa85f64-5717-4562-b3fc-2c963f66afa6",
    "name": "Ada Lovelace",
    "email": "ada@example.com",
    "is_active": true,
    "created_at": "2026-12-03T18:50:00+00:00"
  }
}
```

---

## 4. Verifying Signatures (HMAC-SHA256)

Each webhook subscription has a unique signing secret (`whsec_...`) stored encrypted with **AES-256-GCM** at rest and shown only once at creation (or secret rotation).

The signed message is the ASCII concatenation of the timestamp, a literal `.` character, and the **exact raw request body bytes**:

```text
signed_payload = "<X-OxidStore-Timestamp>.<raw_request_body>"
expected_v1    = hex(HMAC-SHA256(signing_secret, signed_payload))
```

Always:
1. Read the **raw request body bytes** (do not re-serialize parsed JSON).
2. Verify `X-OxidStore-Timestamp` is within an acceptable replay window (e.g., 5 minutes / 300 seconds) and matches the `t=` value in `X-OxidStore-Signature`.
3. Compare the `v1=` hex digest using a **constant-time** comparison function.
4. Store `X-OxidStore-Event-Id` to make your handler idempotent against retries or manual redeliveries.

### Node.js / TypeScript

```ts
import crypto from 'node:crypto'

export function verifyOxidStoreWebhook(
  rawBody: Buffer,
  headers: Record<string, string | undefined>,
  signingSecret: string,
  toleranceSeconds = 300,
): boolean {
  const sigHeader = headers['x-oxidstore-signature']
  const tsHeader = headers['x-oxidstore-timestamp']
  if (!sigHeader || !tsHeader) return false

  const parts = Object.fromEntries(
    sigHeader.split(',').map((kv) => kv.trim().split('=')),
  )
  const timestamp = Number(parts.t)
  const provided = parts.v1
  if (!Number.isFinite(timestamp) || !provided || String(timestamp) !== tsHeader.trim()) {
    return false
  }

  const now = Math.floor(Date.now() / 1000)
  if (Math.abs(now - timestamp) > toleranceSeconds) {
    return false
  }

  const signedPayload = Buffer.concat([Buffer.from(`${timestamp}.`, 'utf8'), rawBody])
  const expected = crypto
    .createHmac('sha256', signingSecret)
    .update(signedPayload)
    .digest('hex')

  const a = Buffer.from(provided, 'utf8')
  const b = Buffer.from(expected, 'utf8')
  return a.length === b.length && crypto.timingSafeEqual(a, b)
}
```

### Python

```python
import hashlib
import hmac
import time


def verify_oxidstore_webhook(
    raw_body: bytes,
    signature_header: str,
    timestamp_header: str,
    signing_secret: str,
    tolerance_seconds: int = 300,
) -> bool:
    parts = dict(
        item.strip().split("=", 1)
        for item in signature_header.split(",")
        if "=" in item
    )
    if parts.get("t") != timestamp_header.strip() or "v1" not in parts:
        return False

    try:
        timestamp = int(parts["t"])
    except ValueError:
        return False

    if abs(int(time.time()) - timestamp) > tolerance_seconds:
        return False

    signed_payload = f"{timestamp}.".encode("utf-8") + raw_body
    expected = hmac.new(
        signing_secret.encode("utf-8"),
        signed_payload,
        hashlib.sha256,
    ).hexdigest()

    return hmac.compare_digest(parts["v1"], expected)
```

### Rust

```rust
use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub fn verify_oxidstore_webhook(
    raw_body: &[u8],
    signature_header: &str,
    timestamp: i64,
    signing_secret: &str,
) -> bool {
    let mut parsed_t = None;
    let mut parsed_v1 = None;
    for part in signature_header.split(',') {
        if let Some((k, v)) = part.trim().split_once('=') {
            match k.trim() {
                "t" => parsed_t = v.trim().parse::<i64>().ok(),
                "v1" => parsed_v1 = Some(v.trim()),
                _ => {}
            }
        }
    }
    let (Some(t), Some(provided_hex)) = (parsed_t, parsed_v1) else {
        return false;
    };
    if t != timestamp {
        return false;
    }

    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes()).expect("valid key");
    mac.update(format!("{timestamp}.").as_bytes());
    mac.update(raw_body);
    let expected_hex: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    if provided_hex.len() != expected_hex.len() {
        return false;
    }
    provided_hex
        .as_bytes()
        .iter()
        .zip(expected_hex.as_bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
```

---

## 5. Delivery, Retries & SSRF Protection

- **Success criteria:** Any `2xx` HTTP response within **10 seconds**.
- **No redirects:** `3xx` responses are never followed and are recorded as failed attempts.
- **Exponential backoff:** Failed deliveries are retried up to **5 attempts** with exponential delays: `30s`, `60s`, `120s`, `240s`. After the 5th attempt fails, the delivery transitions to `failed` and can be replayed manually from the delivery log.
- **Restart & concurrency safety:** The background worker uses PostgreSQL `FOR UPDATE SKIP LOCKED` with a 2-minute processing lease. Multiple OxidStore instances can run concurrently without duplicate deliveries, and any in-flight lease abandoned by a crash is reclaimed automatically.
- **SSRF protection:** Both subscription validation and the HTTP resolver at delivery time reject loopback (`127.0.0.0/8`, `::1`, `localhost`), RFC 1918 private networks (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local/cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT, and non-global IPv6 addresses — **including after DNS resolution** — with proxies disabled.
- **Local development override:** Set `WEBHOOKS_ALLOW_PRIVATE_TARGETS=true` to allow loopback or private network targets during local testing. This setting defaults to **off** (`false`) and must remain disabled in production.

---

## 6. Admin API & MCP Tools

All `/api/v1/admin/webhooks` endpoints require an authenticated user with the **`admin`** role (`operator` accounts receive HTTP `403 Forbidden`).

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/api/v1/admin/webhooks` | List all webhook subscriptions (no signing secrets) |
| `POST` | `/api/v1/admin/webhooks` | Create a subscription (returns `signing_secret` once) |
| `GET` | `/api/v1/admin/webhooks/events` | List supported domain event names |
| `GET` | `/api/v1/admin/webhooks/{id}` | Get a single subscription |
| `PATCH` | `/api/v1/admin/webhooks/{id}` | Update `url`, `events`, `description`, or `is_active` |
| `DELETE` | `/api/v1/admin/webhooks/{id}` | Delete a subscription and its delivery history |
| `POST` | `/api/v1/admin/webhooks/{id}/test` | Send a `webhook.test` event immediately |
| `POST` | `/api/v1/admin/webhooks/{id}/rotate-secret` | Rotate signing secret (returns new `signing_secret` once) |
| `GET` | `/api/v1/admin/webhooks/deliveries` | Paginated delivery log (`subscription_id`, `status`, `event_type`, `page`, `per_page`) |
| `GET` | `/api/v1/admin/webhooks/{id}/deliveries` | Paginated delivery log for one subscription |
| `POST` | `/api/v1/admin/webhooks/deliveries/{delivery_id}/redeliver` | Manually redeliver an event |

### MCP Tools (`webhooks` scope)

- `list_webhooks` — Lists subscriptions without exposing secrets.
- `create_webhook` — Creates a subscription and returns the one-time `signing_secret`.
- `delete_webhook` — Deletes a subscription by UUID.
