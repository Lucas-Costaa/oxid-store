# Security Architecture & Hardening Guide

Security in an e-commerce platform is non-negotiable. This document explains how **OxidStore** protects your **Storefront**, **WebAssembly Plugins**, **Payments/Webhooks**, **AI MCP Tokens**, and **Production Infrastructure** — and lists the exact responsibilities of store owners, storefront developers, and plugin authors.

---

## 1. Storefront Security (`.zip` Uploads & Headless Frontends)

### Built-in Protections
- **Admin-Only Uploads:** `POST /api/v1/admin/storefront/theme/upload` and `DELETE /api/v1/admin/storefront/theme` require a valid **Admin JWT** (`AuthAdmin` extractor).
- **ZIP-Slip & Path Traversal Prevention:** Every file path inside an uploaded `.zip` is sanitized component-by-component; `..`, absolute paths, `__MACOSX`, and drive prefixes are rejected before anything touches disk.
- **ZIP-Bomb Protection:** Uploads are strictly bounded at **50 MB compressed**, **25 MB per file**, **100 MB total uncompressed**, and **2,000 files max**, extracted into an isolated staging directory before replacing `/data/storefront`.
- **Reserved Route Protection:** The Storefront wildcard handler (`spa.rs`) explicitly refuses to shadow `/api/*`, `/admin*`, `/media/*`, `/_ping`, and `/_health`.
- **Security Headers:** All served Storefront responses include:
  - `X-Content-Type-Options: nosniff` (blocks MIME-sniffing XSS)
  - `Referrer-Policy: strict-origin-when-cross-origin`
  - `X-Frame-Options: SAMEORIGIN` on HTML responses (blocks clickjacking)

### Important Trust Boundary for Custom Storefronts
> **Warning:** A Storefront `.zip` served on the **same origin** as `/admin` runs JavaScript in the same browser origin. **Never upload an untrusted third-party `.zip` theme** without reviewing its source code first. If you want strict origin isolation between your Storefront and `/admin`, host your Storefront on a separate domain (e.g., `shop.yourdomain.com`) pointing to `api.yourdomain.com`.

### Sign in with Google (Customers)

- **Link by verified e-mail only.** A Google account is attached to an existing customer by e-mail
  only when the `id_token` says `email_verified: true`. An identity already linked (`provider` and
  `sub`) always wins over e-mail matching, so a later e-mail change at Google does not move the
  account. A Google account with an unverified or missing e-mail creates nothing and links nothing.
  Customers created this way have no usable password. Blocked accounts, and e-mails that belong to
  the team (admin or operator), are refused as in the other sign-ins and are never linked.
- **Open redirect and token leaks.** `return_to` must be on the store's address or in
  `CORS_ALLOW_ORIGINS`. The session token is never put in a URL: the redirect carries a one-minute,
  single-use `login_code`, stored hashed, traded at `POST /storefront/auth/exchange`.
- **Provider checks.** `state`, PKCE verifier and `nonce` are kept on the server, valid for 10
  minutes and used once. The `id_token` must be RS256, verified against Google's keys, with the
  right issuer, audience, expiry and nonce.
- **No SSRF through settings.** Google's addresses are fixed in the code. A test override exists
  (`SOCIAL_LOGIN_TEST_OIDC_URL`) but is ignored when `LOCO_ENV=production` and can not be set from
  the Admin or the API.
- **Secret.** The Client Secret is pasted into the Admin, stored encrypted with `ENCRYPTION_KEY`
  and never returned by the API or the MCP, nor written to logs or the audit log.
- **Pre-registered accounts (pre-hijack).** Registering with a password does not verify the e-mail,
  so someone could register an address they do not own and wait for its owner to use Google. When
  Google links to an existing customer whose e-mail was never proven (the store records a proof
  when a customer signs in with the e-mailed code, resets the password by e-mail, or signs in with
  Google), the link, the removal of the password (replaced by one nobody knows) and the end of every
  session and pending password reset happen in one transaction. The attacker's password and tokens
  stop working; the owner keeps the account through Google or the e-mailed code. Accounts that
  already had a Google account linked count as proven; every other password account is treated as
  unproven once.
- **Login CSRF.** `start` requires a `binding` (32 to 128 URL-safe characters, random, made by the
  theme and kept in `sessionStorage`). Only its SHA-256 hash is stored with the `state`, copied to
  the `login_code`, and compared in constant time at `exchange`. A `login_code` obtained in another
  browser, for example from a link an attacker sends, is useless without the binding. A missing or
  wrong binding answers like an invalid code, and the code is consumed.

---

## 2. WebAssembly Plugin Sandbox (`.oxid`)

Every third-party plugin executes inside an isolated **Extism WebAssembly sandbox** — plugins have **zero** access to your host filesystem, PostgreSQL connection, environment variables, or memory outside their linear Wasm heap.

### Built-in Protections
- **Strict Resource Limits:**
  - **Execution Timeout:** `10 seconds` max per invocation (`WASM_EXEC_TIMEOUT_MS`).
  - **Linear Memory Cap:** `64 MB` max per invocation (`1024` Wasm pages) to prevent OOM DoS attacks.
- **Default-Deny Network Allowlist (`allowed_hosts`):**
  - If a plugin declares no hosts, **all outbound HTTP requests are blocked**.
  - Cloud metadata endpoints (`169.254.169.254`, `metadata.google.internal`, `metadata.goog`, `100.100.100.200`) are **unconditionally blocked** to prevent AWS/GCP/Azure SSRF credential theft.
- **Encrypted Secrets at Rest (`AES-256-GCM`):**
  - All plugin configurations (API keys, S3 secrets, webhook secrets) are encrypted in PostgreSQL with **AES-256-GCM** using a random 96-bit nonce per save.
  - In `LOCO_ENV=production`, OxidStore **refuses** to encrypt or decrypt if `ENCRYPTION_KEY` is missing or shorter than 16 characters.

### Install Review, Secrets and Third-Party Content
- The Admin shows domains, required functions and SHA-256 before anything is written. The review does **not** prove the code is safe, and packages are not signed.
- Secret settings (`secret: true` or `type: password`) are never returned by the Admin API or MCP. The plugin itself still receives them.
- `AGENTS.md` is written by the plugin author and may be read by AI agents. Review it for prompt injection before activating the plugin.
- The Admin **Test** tab calls real external services. It is limited to `address` and `shipping` plugins.
- `GET /api/v1/storefront/address/{zip}` is public and has **no rate limit**. Add one at your reverse proxy.

### Version History
- Plugin rollback verifies the stored files against the recorded hash.
- Theme history lives in `.oxid-versions/` inside `storage/themes/` and is never served over HTTP.

### Rules for Payment Plugin Authors (Webhooks)
- **Always verify webhook signatures inside `handle_webhook`!** The Core passes raw `headers` and raw `body` bytes + your encrypted `config` (containing your webhook signing secret) to your Wasm plugin. Verify HMAC-SHA256 / Stripe-Signature / MercadoPago signature before returning `WebhookAction::MarkPaid`.
- **Never trust unauthenticated webhooks in production:** OxidStore automatically disables the built-in `pix-mock` provider whenever `LOCO_ENV=production` (unless explicitly overridden with `ENABLE_MOCK_PAYMENTS=true` for staging).

### Outbound Webhooks Hardening
- **Admin-Only Management:** `/api/v1/admin/webhooks` requires the `admin` role (`operator` users receive HTTP `403`).
- **Encrypted Signing Secrets:** Secrets (`whsec_...`) are encrypted with **AES-256-GCM** using `ENCRYPTION_KEY` and revealed only once on creation or rotation.
- **HMAC-SHA256 Signatures:** Every delivery signs `"{timestamp}.{raw_body}"` in `X-OxidStore-Signature` alongside `X-OxidStore-Timestamp` and `X-OxidStore-Event-Id`.
- **SSRF & Redirect Blocking:** Targets resolving to loopback, private, or link-local addresses are refused both on registration and inside the HTTP resolver at delivery time; HTTP redirects are never followed. Leave `WEBHOOKS_ALLOW_PRIVATE_TARGETS` unset/false in production.
- **Sanitized Payloads:** Password hashes, tokens, and secrets are never included in domain event or webhook payloads.

---

### Integration Plugins

- Declared events, actions and data access are shown at installation. Asking for more requires a
  new review.
- Plugins return actions from a closed list. The core validates each one, limits them to 50 per
  call and records the plugin as the author in the audit log.
- No action moves money or approves a return.
- `order_details` shares customer e-mail and address with the plugin, which may send them to the
  domains in `permissions`. Install only plugins you trust and name them in your privacy policy.
- `invoice_data` also shares the CPF or CNPJ. It is approved on its own, and limits the plugin to the
  exact hosts the owner approved. An `oauth_callback` address is public: the plugin checks `state`.
  Plugin storage keys that start with `secret:` are encrypted in the database.
- The inbound webhook address is public; the plugin must verify the sender.

---

## 3. Authentication, Passwords & AI MCP Tokens

- **Password Hashing:** User and Admin passwords are hashed with **Argon2id**.
- **Session Tokens:** Signed **JWT HS512** using a Base64-encoded `JWT_SECRET` (24h expiration in production).
- **MCP API Tokens (`oxid_mcp_...`):**
  - Generated with cryptographically secure randomness, displayed **only once** at creation, and stored in PostgreSQL exclusively as **SHA-256 hashes**.
  - Enforced **least-privilege scopes** per tool (`catalog`, `orders`, `customers`, `discounts`, `plugins`, `webhooks`, `after_sales`, `system`). Revoke any token immediately at `/admin/ai`.
  - Destructive bulk operations (like deleting products or wiping data) are intentionally excluded from default MCP tools.

---

### Team Roles

- Two roles: `admin` (everything) and `operator` (catalog, orders, customers, coupons, media).
  Installing or configuring plugins, themes, store settings, legal pages, AI tokens, webhooks,
  e-mail, refunds, import apply and undo, customer data export and deletion, the audit log and the
  team require `admin`; operators receive `403`.
- Changing a member's role, access or password ends their sessions and forgets their devices. An
  admin cannot change their own role or access, so the store keeps at least one admin.
- AI tokens belong to the store, not to a person: review them when someone leaves.

### Admin Sign-in and Password Recovery

- The Admin API accepts only tokens issued by the Admin sign-in; a storefront token of an admin user
  is refused.
- Sign-in codes are stored hashed (Argon2id), expire in 10 minutes, accept 5 attempts, and are
  limited to 5 per admin every 15 minutes.
- Remembered devices and reset links are stored only as SHA-256 hashes. A password reset raises the
  user's token version, which ends sessions and forgets devices.
- "Forgot password" answers the same whether or not the e-mail exists.
- The audit log records that a code was issued, used, and a device remembered or revoked, never the
  code itself.

---

### Page Metadata

Catalog text written into the storefront HTML is escaped, structured data cannot close its `<script>`
tag, and public addresses come from `APP_HOST`, never from the request.

---

### Product Reviews and Photo Uploads

- Off by default. Only a signed-in customer who has a paid, processing, shipped or delivered order
  with the product can review it; the server checks this on every write, one review per customer and
  product (database `UNIQUE`), and someone else's review answers `404`.
- Nothing is public before the owner approves it. Public lists show first name and the initial of the
  last name only, never the e-mail. Draft and archived products expose no reviews.
- Text is plain: control characters are dropped and anything that looks like an HTML tag is refused.
  Themes must still print it as text, never as HTML.
- Photos: at most 3 per review, 5 MB each; the type is decided from the first bytes (JPEG, PNG, WebP,
  GIF), never from the file name or `Content-Type`, so SVG, HTML and scripts are refused. EXIF, XMP and
  comments of JPEG, and text, EXIF and time chunks of PNG, are removed (WebP and GIF are stored as sent).
  Files are stored with the active storage provider under `reviews/<review>/<id>.<ext>`; the address is
  not secret, so a photo of a review not yet approved is reachable by someone who knows the exact link.
- Limits: reviews per address (20 an hour) and per customer (10 an hour); photos per address (30 an
  hour) and per customer (15 an hour). Counters are per process, like the other limits.
- Deleting or anonymizing a customer deletes their reviews and photo files, and the data export lists
  their reviews.
- MCP: the `reviews` scope covers moderation. Review text is untrusted input for an agent.

### Personal Data

- Account deletion needs the password and anonymizes in one transaction, including copies in the event
  queue, webhook deliveries and audit log. `customer.deleted` tells integrations to do the same.
- Only orders linked to the account are exported or anonymized. Guest orders are not matched by e-mail,
  because e-mail addresses are not verified.
- Tracking scripts must be `https` and accept only `data-*` attributes.

---

## 4. Database & Checkout Integrity

- **Parameterized Queries:** SeaORM uses parameterized SQL queries everywhere — eliminating SQL injection.
- **ACID Stock & Coupon Locking:** Checkout locks `product_variants` and `discounts` rows with `SELECT ... FOR UPDATE` inside a single PostgreSQL transaction, preventing overselling and coupon race conditions.
- **Integer Cents (`i64`):** All prices, discounts, shipping rates, and totals are server-computed in integer cents from database rows and active shipping plugins — client-supplied `discount_cents` and `shipping_cents` are ignored, and `POST /api/v1/storefront/shipping/rates` prefers the server-side `store_settings.shipping_origin_zip` setting.
- **Read-Only Audit Trail (`audit_logs`):** Admin and MCP mutations (catalog, variants, prices, stock, collections, discounts, orders, customer toggles, settings, plugins, themes, and API tokens) as well as stock changes are recorded in PostgreSQL with before/after diffs of changed fields only. Passwords, raw tokens, and plugin secrets are sanitized and never persisted. `GET /api/v1/admin/audit-logs` and `GET /api/v1/admin/variants/{id}/stock-history` require the `admin` role (operators receive `403`) and expose no edit or delete endpoints.

---

## 5. Production Security Checklist

Before opening your store to real customers:

1. **Set `LOCO_ENV=production`** — disables `pix-mock`, disables SQL query logging, enforces strong `ENCRYPTION_KEY`, and hides debug backtraces.
2. **Generate unique random secrets in `.env`:**
   - `JWT_SECRET=$(openssl rand -base64 32)`
   - `ENCRYPTION_KEY=$(openssl rand -hex 24)`
   - `POSTGRES_PASSWORD=$(openssl rand -hex 24)`
3. **Terminate TLS/HTTPS at a reverse proxy** (Caddy, Traefik, Nginx, Coolify, or Cloudflare) — never serve Admin or checkout over plain HTTP.
4. **Restrict CORS in `core/config/production.yaml`** (or at your reverse proxy) to your exact storefront domain(s) instead of `*` when running an external frontend.
5. **Keep PostgreSQL private** — do not expose port `5432` to the public internet (the default `docker-compose.yml` already keeps Postgres strictly on the internal Docker network).
6. **Review `.oxid` plugins and `.zip` storefronts** before installing them in production.
7. **Grant minimal MCP scopes** — e.g., give a catalog-writing AI agent only the `catalog` scope, not `orders` or `plugins`.
