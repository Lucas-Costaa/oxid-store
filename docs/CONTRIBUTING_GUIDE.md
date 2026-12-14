# Core Contributor Guide (System Developers)

This guide covers **Journey 4 (Core / System Developer)** — engineers who want to hack on OxidStore itself (Rust backend, SeaORM migrations, Vue 3 Admin, embedded Storefront, or built-in MCP server).

---

## 1. Prerequisites & Philosophy

OxidStore is strictly **Docker-first**. You do **not** need Rust, Cargo, Node.js, or PostgreSQL installed on your host machine — everything runs reproducibly inside Docker containers.

- Docker & Docker Compose v2
- Git

---

## 2. Booting the Development Environment

```bash
git clone https://github.com/oxid-store/oxid-store.git
cd oxid-store
cp .env.example .env

# Start Rust Core (cargo watch hot-reload) + PostgreSQL 17
docker compose -f docker-compose.dev.yml up -d
```

Follow the live Rust compiler and server logs:

```bash
docker logs -f oxidstore_core_dev
```

Create a local dev admin user:

```bash
docker exec oxidstore_core_dev cargo loco task create_admin \
  email:admin@oxidstore.local \
  password:"<choose-a-strong-password>"
```

Signing in to the Admin asks for a code. In development it is written to the log:

```bash
docker logs oxidstore_core_dev 2>&1 | grep "sign-in code" | tail -1
```

Set `ADMIN_LOGIN_CODE=off` in `.env` to skip it.

### Optional Dev Profiles

```bash
# Local S3-compatible object storage (RustFS on ports 9100/9101)
docker compose -f docker-compose.dev.yml --profile s3 up -d

# Admin SPA Vite HMR dev server
docker compose -f docker-compose.dev.yml --profile admin-dev up -d

# Valkey cache (Redis-compatible)
docker compose -f docker-compose.dev.yml --profile cache up -d
```

---

## 3. Monorepo Map

| Directory | Stack | Responsibility |
| :--- | :--- | :--- |
| `core/` | Rust · Loco.rs 1.4 · SeaORM 2.0 · Extism | REST API (`/api/v1`), ACID checkout, Wasm plugin host, native MCP server, and `rust-embed` SPA serving. |
| `core/migration/` | `sea-orm-migration` 2.0 | All PostgreSQL 17 schema migrations (`mYYYYMMDD_NNNNNN_*.rs`). |
| `admin/` | Vue 3 · TypeScript · Vite | Embedded Admin SPA (`/admin`) built with the **Oriental Brutalismo** design system (`admin/src/styles/`). |
| `storefront/` | Vue 3 · TypeScript · Tailwind v4 | Embedded reference Storefront SPA (`/`) consuming `/api/v1/storefront/*`. |
| `examples/plugin-s3-storage/` | Rust · `extism-pdk` | Real S3/R2/MinIO Wasm plugin reference (`s3-storage.oxid`). |
| `docs/` | VitePress | Documentation site (GitHub Pages) + live MCP documentation resources. |

---

## 4. Common Development Commands

### Rust Backend (inside `oxidstore_core_dev`)

```bash
# Type-check / compile check
docker exec oxidstore_core_dev cargo check

# Run tests
docker exec oxidstore_core_dev cargo test

# Check migration status
docker exec oxidstore_core_dev cargo loco db status
```

### Rebuilding Embedded Admin & Storefront SPAs

Because `core` embeds `admin/dist` and `storefront/dist` via `rust-embed`, rebuild the SPAs with Docker Node whenever you edit Vue files:

```bash
# Build Admin SPA
docker run --rm -v "$(pwd)/admin:/app/admin" -w /app/admin node:22-alpine sh -c "npm run build"

# Build Storefront SPA
docker run --rm -v "$(pwd)/storefront:/app/storefront" -w /app/storefront node:22-alpine sh -c "npm run build"

# Trigger rust-embed recompile in cargo watch
touch core/src/controllers/admin/spa.rs core/src/controllers/storefront/spa.rs
```

### Previewing the Docs Site Locally

```bash
docker run --rm -p 5173:5173 -v "$(pwd)/docs:/app/docs" -w /app/docs node:22-alpine sh -c "npm run dev -- --host"
```

### Development Harness

To prove a feature on a clean store (and to test the "no plugin installed" rule) without
building a database by hand, use the harness in `scripts/harness/`. It needs Docker (for the dev
Postgres container `oxidstore_postgres_dev`), Rust, `curl` and `jq`.

```bash
docker compose -f docker-compose.dev.yml up -d postgres   # once
scripts/harness/plugins/build.sh                          # optional: builds the fake plugins (Docker)
scripts/harness/up.sh                                     # throwaway database + core on a free port
scripts/harness/seed.sh                                   # sample products, coupons, customer, settings
scripts/harness/scenarios/run-all.sh                      # every scenario; or run one file
scripts/harness/down.sh                                   # stops the core, drops the database, removes the temp folder
```

Without the plugin packages the scenarios that need them print `SKIP` with the reason. See
`scripts/harness/README.md` for the helpers, the scenarios and how to add one. It is not part of
the GitHub workflows yet; to run it in CI, start the Postgres service, then call `up.sh`,
`scenarios/run-all.sh` and `down.sh` in one job (the exit code is non-zero when a scenario fails).

### Optional: code knowledge graph

If you use [graphify](https://github.com/Graphify-Labs/graphify), `graphify update .` builds a local
graph of the code, and `graphify query "<question>"` searches it. The output in `graphify-out/` is
ignored by git: each person builds their own. Nothing in the project requires it.

---

## 5. Engineering Conventions

1. **Integer Cents Only (`i64`):** Never introduce `f32`/`f64` for prices, discounts, shipping, or totals.
2. **Pragmatic Rust:** Prefer owned types (`String`, `Uuid`, concrete DTO structs) across service/controller boundaries and keep business logic inside `core/src/services/`. Declare routes only in `core/src/routes/`.
3. **ACID Stock & Coupons:** Any stock deduction or coupon usage increment must run inside a database transaction with `SELECT ... FOR UPDATE`.
4. **Admin UI Design System:** All Admin views must use the Oriental Brutalismo classes from `admin/src/styles/tokens.css` and `components.css` (`.card`, `.bento`, `.field-wrap`, `.field`, `.label`, `.btn`, `.tag`).
5. **Commit Messages:** Use clean Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`).
6. **Keep MCP & Docs in Sync:** Whenever you add an admin capability or storefront endpoint, expose it in `core/src/controllers/admin/mcp.rs` and update the matching guide in `docs/`.
7. **Plan for "no plugin installed":** a store starts without plugins, and some stores never have a payment plugin (a catalog where every product is "price on request" is a valid store). Any feature that depends on a plugin (payment, shipping, e-mail, storage, AI) must say what happens when that plugin is missing, off or too old, and must be safe in that case: the option stays hidden, the default behaviour stays as it was, nothing charges or promises what no plugin can deliver. See "When no plugin is installed" in `docs/PLUGINS_GUIDE.md`.
