# Documentação da OxidStore {#oxidstore-documentation}

Boas-vindas ao hub de documentação da **OxidStore**. Todos os guias ficam junto do código-fonte — e os guias do core sobre API e IA também são servidos automaticamente como **MCP Resources**, para que agentes de IA possam lê-los em tempo real.

## Escolha sua jornada {#choose-your-journey}

| # | Jornada | Guia | Para quem é |
| :--- | :--- | :--- | :--- |
| **01** | **Dono da loja** | [Guia de deploy em produção](./DEPLOY_GUIDE.md) | Rodar a OxidStore em produção numa VPS, Coolify ou Portainer usando a imagem Docker pronta — sem compilação. |
| **01** | **Dono da loja** | [Guia do dono da loja](./OWNER_GUIDE.md) | Usar o Admin: catálogo, pedidos, devoluções, privacidade, equipe e IA. |
| **02** | **Desenvolvedor de storefront** | [Guia da Storefront (API headless)](./STOREFRONT_GUIDE.md) | Construir uma storefront própria da sua marca em Next.js, Nuxt, Vue, Astro ou mobile sobre `/api/v1/storefront/*`. |
| **03** | **Autor de plugins** | [Guia de plugins WebAssembly](./PLUGINS_GUIDE.md) | Criar plugins `.oxid` isolados em sandbox para gateways de pagamento, cotação de frete, busca de endereço ou armazenamento S3/R2/MinIO. |
| **04** | **Contribuidor do core** | [Guia do contribuidor do core](./CONTRIBUTING_GUIDE.md) | Trabalhar na própria OxidStore (backend Rust/Loco.rs, migrations do SeaORM, Admin em Vue 3, Storefront embutida). |

## Referências do core {#core-references}

- [**Referência da API HTTP**](./API.md) — A descrição OpenAPI servida por toda loja.
- [**Roadmap**](./ROADMAP.md) — Trabalho planejado: fundações, SEO e GEO, privacidade, pós-venda e plugins de integração.
- [**Arquitetura do core**](./ARCHITECTURE.md) — Design de binário único, checkout ACID, reaper de reserva de estoque, segredos de plugins em AES-256-GCM e atualizador via GitHub Releases.
- [**Guia de segurança e hardening**](./SECURITY.md) — Proteções do `.zip` da storefront, limites do sandbox Wasm, verificação de webhooks, segurança de tokens MCP e checklist de produção.
- [**Administração com IA (MCP nativo)**](./AI_MCP_GUIDE.md) — Gerar tokens `oxid_mcp_...` com escopo e gerenciar sua loja pelo Antigravity, Claude Code ou OpenCode.
- [**Eventos de domínio e webhooks de saída**](./WEBHOOKS_GUIDE.md) — Outbox transacional de eventos, exemplos de payload, verificação de assinatura HMAC-SHA256, novas tentativas e proteção contra SSRF.

## Princípios de design {#core-design-principles}

1. **Zero floats para dinheiro:** Todo campo monetário na API e no banco é um `i64` inteiro em centavos (`12990` = `$129.90`).
2. **Docker-first:** Nenhuma dependência obrigatória no host — Rust, Node e PostgreSQL rodam em contêineres.
3. **Headless-first com um padrão embutido:** A Storefront em Vue 3 embutida em `/` consome exatamente a mesma API pública disponível para qualquer frontend externo.
4. **Extensibilidade em sandbox:** Os plugins rodam dentro de sandboxes WebAssembly do **Extism**, com allowlists de rede explícitas (`allowed_hosts`) e configurações criptografadas em repouso com **AES-256-GCM**.
5. **Nativo para IA desde o início:** A documentação e as ferramentas de administração da loja são cidadãs de primeira classe, expostas via **MCP**.
