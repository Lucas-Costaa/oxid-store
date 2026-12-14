# OxidStore Architecture

**OxidStore** is designed for operational simplicity (a single binary + PostgreSQL) without compromising transactional integrity, plugin security, or headless extensibility.

## High-Level Overview

```mermaid
flowchart LR
  Client["Storefront / Mobile / Browser"] --> Core["OxidStore Core (Rust + Loco.rs)"]
  AdminUI["Admin SPA (/admin)"] --> Core
  AICli["AI CLI (Antigravity / Claude / OpenCode)"] -->|"JSON-RPC 2.0 (POST /api/v1/mcp)"| Core
  Core --> PG[("PostgreSQL 17")]
  Core --> Wasm["Extism Wasm Sandbox (.oxid plugins)"]
  Wasm -->|"allowed_hosts"| External["Gateways / Shipping / S3 · R2 · MinIO"]
```

## Technical Pillars

### 1. Single Binary with Embedded SPAs
- The **Rust + Loco.rs 1.4** backend embeds the production bundles of both the **Admin** (`admin/dist` at `/admin`) and the **Storefront** (`storefront/dist` at `/`) using `rust-embed`.
- The production container (`docker/Dockerfile`) uses a multi-stage build (`admin-builder` + `storefront-builder` + `cargo-chef` + `debian:bookworm-slim`), yielding a lean, self-contained image.

### 2. Database & Transactional Integrity
- **PostgreSQL 17** managed with **SeaORM 2.0** and automatic migrations (`auto_migrate`).
- **Integer Cents (`i64`):** Prices, discounts, shipping, and order totals are always stored and transmitted in integer cents (`price_cents`, `total_cents`) to eliminate floating-point rounding bugs.
- **ACID Checkout:**
  - During checkout, product variants (`product_variants`) and coupons (`discounts`) are locked with `SELECT ... FOR UPDATE` inside a single database transaction.
  - Stock is reserved (`reserved_quantity`) for a configurable window (`reservation_expires_at`).
  - A background worker (`ReservationReaperInitializer`, every 60s) automatically releases stock reservations for expired `pending_payment` orders.

### Routes and Files
- Every route is declared in `core/src/routes/`: `api.rs` (everything under `/api`) and `web.rs` (media, Admin panel, storefront). Controllers only hold handlers.
- Persistent files live under `STORAGE_PATH` in `media/`, `plugins/`, `themes/` and `logs/` (see the [Deploy Guide](./DEPLOY_GUIDE.md#_5-the-storage-folder)).

### 3. Authentication & Authorization
- **Users & Admins:** Passwords hashed with **Argon2id** and **JWT HS512** tokens (`JWT_SECRET` in Base64).
- **MCP & Automation:** Dedicated API tokens prefixed with `oxid_mcp_...`, stored in PostgreSQL strictly as **SHA-256** hashes with granular scopes (`catalog`, `orders`, `customers`, `discounts`, `plugins`, `webhooks`, `after_sales`, `system`).

### 4. WebAssembly Plugin Engine (`.oxid`)
- Plugin versions are recorded in `plugin_versions` with a copy under `{plugins}/{slug}/versions/`; themes keep their history in `storage/themes/`.
- Plugins are standard ZIP archives (`.oxid`) containing `manifest.json` + `plugin.wasm`, plus an optional `AGENTS.md`.
- Packages are reviewed before install: required exports per type are validated, and updates that change type, add domains or leave required settings empty disable the plugin.
- Executed inside an **Extism** sandbox with:
  - Explicit network allowlisting (`allowed_hosts`, normalized without ports).
  - Sensitive configuration values (API keys, S3 secrets) encrypted at rest in PostgreSQL using **AES-256-GCM** (key derived from `ENCRYPTION_KEY`).
- Supported interfaces:
  - `PaymentProvider` (checkout + webhooks at `/api/v1/webhooks/plugins/{slug}`)
  - `ShippingProvider` (shipping rate quotes)
  - Address lookup (`address` plugins behind `GET /api/v1/storefront/address/{zip}`)
  - `StorageProvider` (media upload/delete; native `local-storage` fallback or S3/R2/MinIO Wasm plugin)

### 5. Domain Event Outbox & Outbound Webhooks
- Domain events (`invoice.updated`, `order.created`, `order.paid`, `order.status_changed`, `order.canceled`, `stock.changed`, `product.created`, `product.updated`, `product.deleted`, `customer.created`, `customer.deleted`, `shipment.updated`, `return.requested`, `return.updated`, `refund.updated`) are written to `domain_events` inside the **same database transaction** as the mutation that caused them.
- `integration` plugins get their own job queue (`plugin_jobs`), filled in the dispatch transaction and run outside it with retries. They change the store only through validated actions.
- After-sales data (shipments, returns, refunds) lives in the core. Refunds of one order never add up to more than its total.
- A background worker (`WebhookDispatcherInitializer`) drains `domain_events` with `FOR UPDATE SKIP LOCKED` through the `EventSubscriber` trait (allowing future integration plugins to consume the same queue alongside outbound webhooks).
- Outbound HTTP webhooks (`webhook_subscriptions`, `webhook_deliveries`) store AES-256-GCM encrypted signing secrets, sign requests with HMAC-SHA256 over `"{timestamp}.{body}"`, refuse redirects and non-public/SSRF targets (including after DNS resolution), and retry with exponential backoff.

### 6. Immutable Audit Log & Stock History
- Administrative, MCP, customer, plugin, and system writes are recorded in `audit_logs` (`actor_type`, `actor_id`, `actor_label`, `action`, `entity_type`, `entity_id`, `changes` JSONB diff of changed fields only, `ip`, `created_at`).
- Stock mutations (`initial_stock`, `manual_adjustment`, `checkout_reservation`, `payment_confirmed`, `order_canceled`, `reservation_expired`) record delta and reason as `variant.stock_change` events, queryable per variant via `GET /api/v1/admin/variants/{variant_id}/stock-history`.
- Audit browsing (`GET /api/v1/admin/audit-logs`) is strictly read-only and restricted to the `admin` role. Passwords, API tokens, and plugin secrets are never stored.

### 7. GitHub Releases Updates
- In **Settings (`/admin/settings`)**, the Admin checks the latest GitHub Release (including pre-release fallback) via `GET /api/v1/admin/system/update-check`.
- Optionally, Docker deployments started with `--profile auto-update` (Watchtower sidecar) can trigger a 1-click update via `POST /api/v1/admin/system/update-trigger`.
