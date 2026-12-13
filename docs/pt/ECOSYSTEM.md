# Ecossistema {#ecosystem}

O OxidStore é um core com repositórios ao redor. Todos ficam na organização `oxid-store` no
GitHub. Esta página diz para que serve cada um e como eles se conectam.

| Repositório | Visibilidade | O que é |
| :--- | :--- | :--- |
| `oxid-store` | público | O core: API em Rust, host de plugins Wasm, servidor MCP, Admin e a storefront de referência embutida no binário. Publicado como a imagem `ghcr.io/oxid-store/oxid-store`. |
| `oxid-store-front-sample` | público | O tema de referência: uma storefront Vue independente que conversa com o core por HTTP. O `AGENTS.md` dele lista os recursos do core que todo tema deve seguir. |
| `oxid-store-plugin-asaas` | público | Plugin de pagamento (Pix, boleto, cartão, parcelamento). Publicado como `asaas.oxid`. |
| `oxid-store-plugin-superfrete` | privado por enquanto | Plugin de frete (cotações). Publicado como `superfrete.oxid`. |
| `oxid-cloud` | privado | Plano de controle para gerenciar várias instâncias do OxidStore. Por enquanto, só um README. |
| `oxid-store-site` | privado | O site institucional. Por enquanto, só um README. |

## Como eles se conectam {#how-they-connect}

- Um tema ou qualquer front-end lê e escreve no core somente por `/api/v1/storefront/*`
  (documentado pelo OpenAPI do core e em [STOREFRONT_GUIDE.md](./STOREFRONT_GUIDE.md)).
- Um plugin é um arquivo Wasm que o dono da loja instala no Admin. Ele declara o que faz no manifest
  (tipo, capabilities como `supports_installments`); o core decide o que oferecer a partir disso.
  Veja [PLUGINS_GUIDE.md](./PLUGINS_GUIDE.md).
- Donos de loja e assistentes de IA gerenciam uma loja pelo servidor MCP
  ([AI_MCP_GUIDE.md](./AI_MCP_GUIDE.md)); o Admin usa os mesmos serviços.
- Uma mudança que toca um contrato (campo da API, configuração, flag do manifest) geralmente precisa de
  um pull request no core primeiro e depois no tema e nos plugins. Faça o merge do core, publique a
  versão e só então publique os demais, para que nada dependa de uma versão que ainda não foi publicada.

## Onde testar o quê {#where-to-test-what}

- Comportamento do core: o harness em `scripts/harness/` (plugins falsos de pagamento e frete, cenários).
- Um tema: rode-o contra um core de desenvolvimento; o README dele explica o ambiente.
- Um plugin real contra o provedor: sandbox do provedor, com as chaves coladas somente no Admin.
