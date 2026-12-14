# Arquitetura do OxidStore {#oxidstore-architecture}

O **OxidStore** foi projetado para ter simplicidade operacional (um único binário + PostgreSQL) sem abrir mão da integridade transacional, da segurança dos plugins nem da extensibilidade headless.

## Visão geral {#high-level-overview}

```mermaid
flowchart LR
  Client["Storefront / Mobile / Browser"] --> Core["OxidStore Core (Rust + Loco.rs)"]
  AdminUI["Admin SPA (/admin)"] --> Core
  AICli["AI CLI (Antigravity / Claude / OpenCode)"] -->|"JSON-RPC 2.0 (POST /api/v1/mcp)"| Core
  Core --> PG[("PostgreSQL 17")]
  Core --> Wasm["Extism Wasm Sandbox (.oxid plugins)"]
  Wasm -->|"allowed_hosts"| External["Gateways / Shipping / S3 · R2 · MinIO"]
```

## Pilares técnicos {#technical-pillars}

### 1. Binário único com SPAs embutidas {#_1-single-binary-with-embedded-spas}
- O backend **Rust + Loco.rs 1.4** embute os bundles de produção do **Admin** (`admin/dist` em `/admin`) e da **Storefront** (`storefront/dist` em `/`) usando `rust-embed`.
- O container de produção (`docker/Dockerfile`) usa um build multi-stage (`admin-builder` + `storefront-builder` + `cargo-chef` + `debian:bookworm-slim`), gerando uma imagem enxuta e autocontida.

### 2. Banco de dados e integridade transacional {#_2-database-transactional-integrity}
- **PostgreSQL 17** gerenciado com **SeaORM 2.0** e migrations automáticas (`auto_migrate`).
- **Centavos inteiros (`i64`):** preços, descontos, frete e totais de pedidos são sempre armazenados e transmitidos em centavos inteiros (`price_cents`, `total_cents`), eliminando bugs de arredondamento de ponto flutuante.
- **Checkout ACID:**
  - No checkout, as variantes de produto (`product_variants`) e os cupons (`discounts`) são travados com `SELECT ... FOR UPDATE` dentro de uma única transação de banco de dados.
  - O estoque é reservado (`reserved_quantity`) por uma janela configurável (`reservation_expires_at`).
  - Um worker em segundo plano (`ReservationReaperInitializer`, a cada 60s) libera automaticamente as reservas de estoque dos pedidos `pending_payment` expirados.

### Rotas e arquivos {#routes-and-files}
- Toda rota é declarada em `core/src/routes/`: `api.rs` (tudo sob `/api`) e `web.rs` (mídia, painel Admin, storefront). Os controllers só contêm handlers.
- Os arquivos persistentes ficam em `STORAGE_PATH`, nas pastas `media/`, `plugins/`, `themes/` e `logs/` (veja o [Guia de Deploy](./DEPLOY_GUIDE.md#_5-the-storage-folder)).

### 3. Autenticação e autorização {#_3-authentication-authorization}
- **Usuários e admins:** senhas com hash **Argon2id** e tokens **JWT HS512** (`JWT_SECRET` em Base64).
- **MCP e automação:** tokens de API dedicados com prefixo `oxid_mcp_...`, armazenados no PostgreSQL estritamente como hashes **SHA-256**, com escopos granulares (`catalog`, `orders`, `customers`, `discounts`, `plugins`, `webhooks`, `after_sales`, `system`).

### 4. Motor de plugins WebAssembly (`.oxid`) {#_4-webassembly-plugin-engine-oxid}
- As versões dos plugins são registradas em `plugin_versions`, com uma cópia em `{plugins}/{slug}/versions/`; os temas mantêm o histórico em `storage/themes/`.
- Os plugins são arquivos ZIP padrão (`.oxid`) contendo `manifest.json` + `plugin.wasm`, mais um `AGENTS.md` opcional.
- Os pacotes são revisados antes da instalação: as exportações exigidas por tipo são validadas, e atualizações que mudam o tipo, adicionam domínios ou deixam configurações obrigatórias vazias desativam o plugin.
- Executados dentro de um sandbox **Extism** com:
  - Allowlist de rede explícita (`allowed_hosts`, normalizado sem portas).
  - Valores de configuração sensíveis (chaves de API, segredos do S3) criptografados em repouso no PostgreSQL com **AES-256-GCM** (chave derivada de `ENCRYPTION_KEY`).
- Interfaces suportadas:
  - `PaymentProvider` (checkout + webhooks em `/api/v1/webhooks/plugins/{slug}`)
  - `ShippingProvider` (cotações de frete)
  - Consulta de endereço (plugins `address` por trás de `GET /api/v1/storefront/address/{zip}`)
  - `StorageProvider` (upload/exclusão de mídia; fallback nativo `local-storage` ou plugin Wasm S3/R2/MinIO)

### 5. Outbox de eventos de domínio e webhooks de saída {#_5-domain-event-outbox-outbound-webhooks}
- Os eventos de domínio (`invoice.updated`, `order.created`, `order.paid`, `order.status_changed`, `order.canceled`, `stock.changed`, `product.created`, `product.updated`, `product.deleted`, `customer.created`, `customer.deleted`, `shipment.updated`, `return.requested`, `return.updated`, `refund.updated`) são gravados em `domain_events` dentro da **mesma transação de banco de dados** da mutação que os causou.
- Plugins `integration` têm a própria fila de jobs (`plugin_jobs`), preenchida na transação de despacho e executada fora dela, com novas tentativas. Eles alteram a loja somente por ações validadas.
- Os dados de pós-venda (envios, devoluções, reembolsos) ficam no core. Os reembolsos de um pedido nunca somam mais do que o total dele.
- Um worker em segundo plano (`WebhookDispatcherInitializer`) esvazia `domain_events` com `FOR UPDATE SKIP LOCKED` por meio da trait `EventSubscriber` (permitindo que futuros plugins de integração consumam a mesma fila junto com os webhooks de saída).
- Os webhooks HTTP de saída (`webhook_subscriptions`, `webhook_deliveries`) guardam segredos de assinatura criptografados com AES-256-GCM, assinam as requisições com HMAC-SHA256 sobre `"{timestamp}.{body}"`, recusam redirecionamentos e destinos não públicos/SSRF (inclusive após a resolução de DNS) e tentam novamente com backoff exponencial.

### 6. Log de auditoria imutável e histórico de estoque {#_6-immutable-audit-log-stock-history}
- As escritas administrativas, de MCP, de clientes, de plugins e do sistema são registradas em `audit_logs` (`actor_type`, `actor_id`, `actor_label`, `action`, `entity_type`, `entity_id`, `changes` com diff JSONB apenas dos campos alterados, `ip`, `created_at`).
- As mutações de estoque (`initial_stock`, `manual_adjustment`, `checkout_reservation`, `payment_confirmed`, `order_canceled`, `reservation_expired`) registram a variação e o motivo como eventos `variant.stock_change`, consultáveis por variante via `GET /api/v1/admin/variants/{variant_id}/stock-history`.
- A consulta à auditoria (`GET /api/v1/admin/audit-logs`) é estritamente somente leitura e restrita ao papel `admin`. Senhas, tokens de API e segredos de plugins nunca são armazenados.

### 7. Atualizações via GitHub Releases {#_7-github-releases-updates}
- Em **Configurações (`/admin/settings`)**, o Admin verifica a última GitHub Release (incluindo o fallback para pré-release) por `GET /api/v1/admin/system/update-check`.
- Opcionalmente, deploys Docker iniciados com `--profile auto-update` (sidecar Watchtower) podem disparar uma atualização com 1 clique por `POST /api/v1/admin/system/update-trigger`.
