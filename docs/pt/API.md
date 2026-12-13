# Referência da API HTTP {#http-api-reference}

Toda loja em execução publica uma descrição [OpenAPI 3.0](https://www.openapis.org/) da sua própria
versão em:

```
GET /api/openapi.json
```

```bash
curl http://localhost:5150/api/openapi.json -o openapi.json
```

Carregue o arquivo em qualquer visualizador OpenAPI ou gerador de clientes.

| Parte | Caminho base | Login |
| :--- | :--- | :--- |
| Storefront | `/api/v1/storefront` | Nenhum, ou um token de cliente obtido em `/auth/login` |
| Admin | `/api/v1/admin` | Token obtido em `/api/v1/admin/auth/login`; algumas rotas exigem o papel `admin` |
| IA (MCP) | `/api/v1/mcp` | Token criado no Admin; veja o [guia de IA](./AI_MCP_GUIDE.md) |
| Webhooks de plugins | `/api/v1/webhooks/plugins/{slug}` | Verificado pelo plugin |

O login do Admin pode responder com `verification_required`; envie o código recebido por e-mail para
`/api/v1/admin/auth/verify`.

## O que ela cobre {#what-it-covers}

Caminhos, métodos, quem pode chamá-los, parâmetros de caminho e de query e corpos de requisição. Os
corpos de resposta ainda não são descritos. Dinheiro é sempre um inteiro em centavos.

## Para quem contribui {#for-contributors}

A referência é gerada em `core/src/services/openapi.rs`. Um teste falha quando uma rota é adicionada ou
removida sem atualizá-la. Os tipos de requisição derivam `schemars::JsonSchema`.
