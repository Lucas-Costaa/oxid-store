<p align="center">
  <img src="./assets/logo.svg" alt="OxidStore Logo" width="112" height="112" />
</p>

<h1 align="center">OxidStore</h1>

<p align="center">
  <strong>Open-source, Docker-first, headless-first, and AI-native e-commerce built with Rust, Loco.rs, and WebAssembly.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.85+-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Loco.rs-1.4-DC2626?style=flat-square" alt="Loco.rs" />
  <img src="https://img.shields.io/badge/PostgreSQL-17-336791?style=flat-square&logo=postgresql&logoColor=white" alt="PostgreSQL 17" />
  <img src="https://img.shields.io/badge/Plugins-Extism%20Wasm-654FF0?style=flat-square&logo=webassembly&logoColor=white" alt="Extism Wasm" />
  <img src="https://img.shields.io/badge/AI-Native%20MCP-121415?style=flat-square" alt="MCP Ready" />
  <img src="https://img.shields.io/badge/Docker-First-2496ED?style=flat-square&logo=docker&logoColor=white" alt="Docker First" />
</p>

---

**OxidStore** combines the performance and memory safety of **Rust** with the productivity of a full-featured framework (**Loco.rs + SeaORM**), an embedded Admin panel and Storefront in **a single binary**, secure extensibility via **WebAssembly plugins (`.oxid`)**, and a **native MCP server** so you can manage your entire store directly from your favorite AI CLI (Antigravity, Claude Code, OpenCode, Cursor).

## Principles

- **A standard for e-commerce.** The core covers what every store needs: catalog, checkout, orders,
  after-sales and privacy. It stays small, stable and compatible between versions.
- **Customize without forking.** Behavior for a specific outside service is a sandboxed plugin. Look
  and feel is a storefront or theme. Neither requires changing the core.
- **Secure by default.** Plugins run in a sandbox, tokens have scopes, risky capabilities need the
  store owner's approval, every change is audited and money is always integer cents.
- **AI as a first-class user.** The store owner can run the store through an AI connected over MCP,
  with scopes and confirmation for actions that cannot be undone.
- **Built to scale.** Rust, PostgreSQL as the single source of truth and a stateless API are the base.
  Running several instances is a goal tracked in the [Roadmap](./docs/ROADMAP.md), not a claim yet.

## Highlights

| Feature | Description |
| :--- | :--- |
| **Single Binary + Embedded SPAs** | The Rust core serves the REST API (`/api/v1`), **Admin** (`/admin`), and **Storefront** (`/`) embedded via `rust-embed`. |
| **AI-Native Administration (MCP)** | Built-in `POST /api/v1/mcp` (JSON-RPC 2.0) endpoint with scoped API tokens (`oxid_mcp_...`), 44 admin tools, and live documentation resources. |
| **Sandboxed Wasm Plugins (`.oxid`)** | Extend payments, shipping, address lookup, and media storage (S3/R2/MinIO) without recompiling the core — running inside an **Extism** sandbox with **AES-256-GCM** encrypted secrets. |
| **After-sales** | Shipment tracking, return requests with restocking and refund records, extended by `integration` plugins for carriers and ERPs. |
| **ACID Checkout & Integer Cents** | Every monetary value is an integer `i64` (cents). Stock reservation uses `SELECT ... FOR UPDATE` with an automatic background reaper for expired orders. |
| **Search and AI Answer Engines** | Theme pages get titles, Open Graph and structured data from the core, plus `sitemap.xml`, `robots.txt`, `llms.txt` and a product feed. |
| **Headless-First** | Use the included Vue 3 Storefront out of the box or build your own in Next.js, Nuxt, Astro, Mobile, or any stack via the public REST API. |
| **Docker-First** | Zero host dependencies. Boot the full stack with `docker compose up` and update directly from GitHub Releases. |

---

## Quick Start (Docker)

All you need is **Docker** and **Docker Compose**.

```bash
# 1. Clone the repository
git clone https://github.com/oxid-store/oxid-store.git
cd oxid-store

# 2. Configure environment variables
cp .env.example .env   # development values; for production follow the Deploy Guide

# 3. Start the development stack (Core + PostgreSQL 17)
docker compose -f docker-compose.dev.yml up -d
```

Create your first administrator account:

```bash
docker exec oxidstore_core_dev cargo loco task create_admin \
  email:admin@oxidstore.local \
  password:"<choose-a-strong-password>"
```

Open in your browser:
- **Storefront:** `http://localhost:5150/`
- **Admin Panel:** `http://localhost:5150/admin`
- **Health Check:** `http://localhost:5150/_ping`

### Optional Docker Profiles

```bash
# With local S3-compatible storage (RustFS) to test the S3 Wasm plugin
docker compose -f docker-compose.dev.yml --profile s3 up -d

# With Valkey cache (Redis-compatible)
docker compose -f docker-compose.dev.yml --profile cache up -d

# Production with optional 1-click auto-update sidecar (Watchtower)
docker compose --profile auto-update up -d
```

---

## AI-Native Administration (Built-in MCP)

1. Open `/admin/ai` in the Admin panel and generate an `oxid_mcp_...` token with the scopes you need (`catalog`, `orders`, `customers`, `discounts`, `plugins`, `webhooks`, `after_sales`, `system`).
2. Point your MCP client to `http://localhost:5150/api/v1/mcp` with `Authorization: Bearer oxid_mcp_...`.
3. Manage your store directly from the terminal:
   - *"List all draft products, rewrite their descriptions and SEO metadata for conversion, and publish those that have stock."*
   - *"Create a 10% coupon `WELCOME10` with a minimum order of $50."*
   - *"Attach the matching image from the media library to product X and set the variant image for the black SKU."*

Read the full guide in [docs/AI_MCP_GUIDE.md](./docs/AI_MCP_GUIDE.md).

---

## Contributing and Security

See [CONTRIBUTING.md](./CONTRIBUTING.md), the [Contributor License Agreement](./CLA.md),
[SECURITY.md](./SECURITY.md) and the [CHANGELOG](./CHANGELOG.md).

---

## Documentation

Project website: [**oxidstore.com.br**](https://oxidstore.com.br/en/) ([português](https://oxidstore.com.br/)).

Browse the full documentation portal on [**docs.oxidstore.com.br**](https://docs.oxidstore.com.br/) or read the Markdown sources in [`docs/`](./docs/README.md):

- [**Documentation Index**](./docs/README.md) — Overview of all 4 user journeys (Store Owner, Storefront Dev, Plugin Author, Core Contributor).
- [**Production Deploy Guide**](./docs/DEPLOY_GUIDE.md) — 3-minute VPS/Coolify/Portainer deploy using the pre-built GHCR image, HTTPS, backups, and updates.
- [**Core Architecture**](./docs/ARCHITECTURE.md) — Data flow, single-binary embedding, ACID checkout, security, and Docker profiles.
- [**Security & Hardening Guide**](./docs/SECURITY.md) — Storefront `.zip` upload safety, Extism Wasm sandbox limits, webhook verification, MCP scopes, and production checklist.
- [**Storefront Guide (Headless API)**](./docs/STOREFRONT_GUIDE.md) — Public REST contracts, store settings, auth, carts, coupons, and checkout.
- [**WebAssembly Plugins Guide (`.oxid`)**](./docs/PLUGINS_GUIDE.md) — How to build, compile, and package payment, shipping, address, and storage plugins.
- [**AI & MCP Administration Guide**](./docs/AI_MCP_GUIDE.md) — Client setup, scoped tokens, tools, and MCP resources.
- [**Core Contributor Guide**](./docs/CONTRIBUTING_GUIDE.md) — Monorepo layout, Docker dev workflow, hot-reload, and engineering conventions.

---

## Repository Structure

```text
oxid-store/
├── assets/                 # Official brand assets (logo.svg)
├── core/                   # Rust backend (Loco.rs 1.4 + SeaORM 2.0 + Extism)
│   ├── config/             # Environment YAML configs
│   ├── migration/          # SeaORM migrations (PostgreSQL 17)
│   └── src/
│       ├── routes/         # Every route: api.rs (/api) and web.rs (media, Admin, storefront)
│       ├── controllers/    # HTTP handlers for those routes
│       ├── models/         # SeaORM entities
│       ├── plugins/        # Traits & WebAssembly Host (Extism)
│       └── services/       # Business logic (catalog, checkout, media, settings)
├── admin/                  # Admin SPA (Vue 3 + TS · Oriental Brutalismo)
├── storefront/             # Default Storefront SPA (Vue 3 + TS + Tailwind v4)
├── examples/
│   └── plugin-s3-storage/  # Real Wasm S3/R2/MinIO storage plugin (AWS SigV4)
├── docker/                 # Multi-stage production & dev Dockerfiles
└── docs/                   # VitePress docs site & live MCP resources
```

---

## License

OxidStore is open source under the [GNU AGPL-3.0](./LICENSE). The default storefront theme and the
example plugins are [MIT](./storefront/LICENSE), and plugins and themes that only use the public
interfaces may use any license. See [LICENSING.md](./LICENSING.md).

The OxidStore name and logo are not covered by these licenses.
