# Guia de Contribuição para o Core (Desenvolvedores do Sistema) {#core-contributor-guide-system-developers}

Este guia cobre a **Jornada 4 (Desenvolvedor do Core / Sistema)** — engenheiros que querem mexer no próprio OxidStore (backend Rust, migrations do SeaORM, Admin em Vue 3, Storefront embutida ou o servidor MCP nativo).

---

## 1. Pré-requisitos e filosofia {#_1-prerequisites-philosophy}

O OxidStore é estritamente **Docker-first**. Você **não** precisa ter Rust, Cargo, Node.js nem PostgreSQL instalados na sua máquina — tudo roda de forma reproduzível dentro de containers Docker.

- Docker e Docker Compose v2
- Git

---

## 2. Subindo o ambiente de desenvolvimento {#_2-booting-the-development-environment}

```bash
git clone https://github.com/oxid-store/oxid-store.git
cd oxid-store
cp .env.example .env

# Start Rust Core (cargo watch hot-reload) + PostgreSQL 17
docker compose -f docker-compose.dev.yml up -d
```

Acompanhe ao vivo o compilador Rust e os logs do servidor:

```bash
docker logs -f oxidstore_core_dev
```

Crie um usuário admin local de desenvolvimento:

```bash
docker exec oxidstore_core_dev cargo loco task create_admin \
  email:admin@oxidstore.local \
  password:"<choose-a-strong-password>"
```

O login no Admin pede um código. Em desenvolvimento, ele é escrito no log:

```bash
docker logs oxidstore_core_dev 2>&1 | grep "sign-in code" | tail -1
```

Defina `ADMIN_LOGIN_CODE=off` no `.env` para pular essa etapa.

### Perfis opcionais de desenvolvimento {#optional-dev-profiles}

```bash
# Local S3-compatible object storage (RustFS on ports 9100/9101)
docker compose -f docker-compose.dev.yml --profile s3 up -d

# Admin SPA Vite HMR dev server
docker compose -f docker-compose.dev.yml --profile admin-dev up -d

# Valkey cache (Redis-compatible)
docker compose -f docker-compose.dev.yml --profile cache up -d
```

---

## 3. Mapa do monorepo {#_3-monorepo-map}

| Diretório | Stack | Responsabilidade |
| :--- | :--- | :--- |
| `core/` | Rust · Loco.rs 1.4 · SeaORM 2.0 · Extism | API REST (`/api/v1`), checkout ACID, host de plugins Wasm, servidor MCP nativo e entrega das SPAs via `rust-embed`. |
| `core/migration/` | `sea-orm-migration` 2.0 | Todas as migrations de schema do PostgreSQL 17 (`mYYYYMMDD_NNNNNN_*.rs`). |
| `admin/` | Vue 3 · TypeScript · Vite | SPA do Admin embutida (`/admin`), construída com o design system **Oriental Brutalismo** (`admin/src/styles/`). |
| `storefront/` | Vue 3 · TypeScript · Tailwind v4 | SPA da Storefront de referência embutida (`/`), que consome `/api/v1/storefront/*`. |
| `examples/plugin-s3-storage/` | Rust · `extism-pdk` | Plugin Wasm S3/R2/MinIO real, usado como referência (`s3-storage.oxid`). |
| `docs/` | VitePress | Site de documentação (GitHub Pages) + recursos de documentação MCP ao vivo. |

---

## 4. Comandos comuns de desenvolvimento {#_4-common-development-commands}

### Backend Rust (dentro de `oxidstore_core_dev`) {#rust-backend-inside-oxidstore-core-dev}

```bash
# Type-check / compile check
docker exec oxidstore_core_dev cargo check

# Run tests
docker exec oxidstore_core_dev cargo test

# Check migration status
docker exec oxidstore_core_dev cargo loco db status
```

### Recompilando as SPAs embutidas do Admin e da Storefront {#rebuilding-embedded-admin-storefront-spas}

Como o `core` embute `admin/dist` e `storefront/dist` via `rust-embed`, recompile as SPAs com o Node do Docker sempre que editar arquivos Vue:

```bash
# Build Admin SPA
docker run --rm -v "$(pwd)/admin:/app/admin" -w /app/admin node:22-alpine sh -c "npm run build"

# Build Storefront SPA
docker run --rm -v "$(pwd)/storefront:/app/storefront" -w /app/storefront node:22-alpine sh -c "npm run build"

# Trigger rust-embed recompile in cargo watch
touch core/src/controllers/admin/spa.rs core/src/controllers/storefront/spa.rs
```

### Visualizando o site de documentação localmente {#previewing-the-docs-site-locally}

```bash
docker run --rm -p 5173:5173 -v "$(pwd)/docs:/app/docs" -w /app/docs node:22-alpine sh -c "npm run dev -- --host"
```

### Harness de desenvolvimento {#development-harness}

Para provar um recurso em uma loja limpa (e testar a regra de "nenhum plugin instalado") sem
montar um banco de dados na mão, use o harness em `scripts/harness/`. Ele precisa de Docker (para o
container Postgres de desenvolvimento `oxidstore_postgres_dev`), Rust, `curl` e `jq`.

```bash
docker compose -f docker-compose.dev.yml up -d postgres   # once
scripts/harness/plugins/build.sh                          # optional: builds the fake plugins (Docker)
scripts/harness/up.sh                                     # throwaway database + core on a free port
scripts/harness/seed.sh                                   # sample products, coupons, customer, settings
scripts/harness/scenarios/run-all.sh                      # every scenario; or run one file
scripts/harness/down.sh                                   # stops the core, drops the database, removes the temp folder
```

Sem os pacotes de plugin, os cenários que dependem deles imprimem `SKIP` com o motivo. Veja
`scripts/harness/README.md` para os helpers, os cenários e como adicionar um. Ele ainda não faz parte
dos workflows do GitHub; para rodá-lo no CI, inicie o serviço Postgres e depois chame `up.sh`,
`scenarios/run-all.sh` e `down.sh` em um único job (o código de saída é diferente de zero quando um cenário falha).

### Opcional: grafo do código

Se você usa o [graphify](https://github.com/Graphify-Labs/graphify), `graphify update .` monta um grafo
local do código, e `graphify query "<pergunta>"` faz buscas nele. A saída em `graphify-out/` é
ignorada pelo git: cada pessoa gera a sua. Nada no projeto depende dele.

---

## 5. Convenções de engenharia {#_5-engineering-conventions}

1. **Somente centavos inteiros (`i64`):** nunca introduza `f32`/`f64` para preços, descontos, frete ou totais.
2. **Rust pragmático:** prefira tipos próprios (`String`, `Uuid`, structs DTO concretas) nas fronteiras entre serviço e controller e mantenha a lógica de negócio dentro de `core/src/services/`. Declare rotas somente em `core/src/routes/`.
3. **Estoque e cupons ACID:** toda baixa de estoque ou incremento de uso de cupom deve rodar dentro de uma transação de banco de dados com `SELECT ... FOR UPDATE`.
4. **Design system da UI do Admin:** todas as telas do Admin devem usar as classes Oriental Brutalismo de `admin/src/styles/tokens.css` e `components.css` (`.card`, `.bento`, `.field-wrap`, `.field`, `.label`, `.btn`, `.tag`).
5. **Mensagens de commit:** use Conventional Commits limpos (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`).
6. **Mantenha o MCP e a documentação em sincronia:** sempre que adicionar uma capacidade do admin ou um endpoint da storefront, exponha-o em `core/src/controllers/admin/mcp.rs` e atualize o guia correspondente em `docs/`.
7. **Planeje para "nenhum plugin instalado":** uma loja começa sem plugins, e algumas lojas nunca terão um plugin de pagamento (um catálogo em que todo produto é "preço sob consulta" é uma loja válida). Qualquer recurso que dependa de um plugin (pagamento, frete, e-mail, armazenamento, IA) deve dizer o que acontece quando esse plugin está ausente, desligado ou antigo demais, e deve ser seguro nesse caso: a opção continua oculta, o comportamento padrão continua como era, nada cobra nem promete o que nenhum plugin pode entregar. Veja "When no plugin is installed" em `docs/PLUGINS_GUIDE.md`.
