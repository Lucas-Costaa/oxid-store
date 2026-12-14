# OxidStore: Guia de Eventos de Domínio e Webhooks de Saída {#oxidstore-domain-events-outbound-webhooks-guide}

O OxidStore registra toda mudança de estado do negócio em um **outbox de eventos de domínio** transacional (`domain_events`), dentro da mesma transação do PostgreSQL da própria mudança. Um dispatcher em segundo plano distribui os eventos aos assinantes, começando pelos **webhooks HTTP de saída**, usando `FOR UPDATE SKIP LOCKED`, o que torna a entrega segura contra reinicializações e segura entre várias instâncias concorrentes.

---

## 1. Eventos Suportados {#_1-supported-events}

As assinaturas podem especificar um ou mais tipos de evento, ou `["*"]` para receber todos os eventos de domínio.

| Evento | Tipo de Entidade | Gatilho |
| :--- | :--- | :--- |
| `order.created` | `order` | O checkout cria um novo pedido (`pending_payment`) |
| `order.paid` | `order` | O pagamento é confirmado (webhook de pagamento ou mudança de status pelo admin) |
| `order.status_changed` | `order` | O status do pedido passa para um novo estado |
| `order.canceled` | `order` | O pedido é cancelado (admin, cliente, webhook de pagamento ou reserva expirada) |
| `stock.changed` | `product_variant` | O estoque ou a quantidade reservada de uma variante muda (criação/atualização da variante, reserva, pagamento, cancelamento) |
| `product.created` | `product` | Um novo produto é criado |
| `product.updated` | `product` | Campos, status ou coleções do produto são atualizados |
| `product.deleted` | `product` | O produto é excluído |
| `customer.created` | `customer` | Um novo cliente se cadastra |
| `customer.deleted` | `customer` | Os dados pessoais de um cliente são apagados. `data` é `{ "id" }`: apague as suas cópias. |
| `shipment.updated` | `shipment` | Uma remessa é criada ou alterada. `data`: `order_id`, `order_number`, `carrier`, `tracking_code`, `tracking_url`, `status`. |
| `return.requested` | `return` | Uma devolução é aberta. `data`: `order_id`, `order_number`, `status`, `return_code`, `restocked`. |
| `return.updated` | `return` | Uma devolução é aprovada, rejeitada, recebida, cancelada ou alterada. Mesmo `data`. |
| `refund.updated` | `refund` | Um reembolso é registrado ou encerrado. `data`: `order_id`, `return_id`, `amount_cents`, `method`, `status`. |
| `invoice.updated` | `invoice` | A nota fiscal de um pedido é gravada ou alterada. `data`: `order_id`, `order_number`, `status`, `number`, `series`, `became_authorized`. Sem chave nem links: consulte o pedido. |
| `webhook.test` | `webhook_subscription` | Evento de teste sintético enviado pela interface do Admin ou por `POST /api/v1/admin/webhooks/{id}/test` |

> **Regra do Dinheiro:** Todo valor monetário nos payloads dos eventos (`subtotal_cents`, `shipping_cents`, `discount_cents`, `total_cents`, `unit_price_cents`) é um inteiro em centavos (`i64`).

> **Política de Dados Sensíveis:** Os payloads nunca contêm hashes de senha, tokens de sessão, chaves de API ou segredos de assinatura. Tanto os construtores de payload quanto um sanitizador recursivo removem as chaves sensíveis antes da persistência e da entrega.

---

## 2. Cabeçalhos da Requisição {#_2-request-headers}

Todo webhook de saída é uma requisição HTTP `POST` com `Content-Type: application/json` e os seguintes cabeçalhos:

| Cabeçalho | Descrição |
| :--- | :--- |
| `X-OxidStore-Event` | Nome do evento (por exemplo, `order.created`, `webhook.test`) |
| `X-OxidStore-Event-Id` | UUID estável do evento de domínio: use-o como a sua **chave de idempotência** |
| `X-OxidStore-Delivery-Id` | UUID do registro desta entrega |
| `X-OxidStore-Timestamp` | Timestamp Unix (segundos, UTC) do momento em que a requisição foi assinada |
| `X-OxidStore-Signature` | Assinatura no formato `t=<timestamp>,v1=<hmac_sha256_hex>` |

---

## 3. Exemplos de Payload {#_3-payload-examples}

Todas as entregas compartilham um envelope JSON padrão, cujo `id` de nível superior é igual a `X-OxidStore-Event-Id`:

### `order.created` {#order-created}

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

### `order.paid` {#order-paid}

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

### `stock.changed` {#stock-changed}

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

### `customer.created` {#customer-created}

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

## 4. Verificando Assinaturas (HMAC-SHA256) {#_4-verifying-signatures-hmac-sha256}

Cada assinatura de webhook tem um segredo de assinatura único (`whsec_...`), guardado criptografado com **AES-256-GCM** em repouso e exibido uma única vez na criação (ou na rotação do segredo).

A mensagem assinada é a concatenação ASCII do timestamp, de um caractere `.` literal e dos **bytes exatos do corpo bruto da requisição**:

```text
signed_payload = "<X-OxidStore-Timestamp>.<raw_request_body>"
expected_v1    = hex(HMAC-SHA256(signing_secret, signed_payload))
```

Sempre:
1. Leia os **bytes brutos do corpo da requisição** (não serialize de novo o JSON já interpretado).
2. Verifique se o `X-OxidStore-Timestamp` está dentro de uma janela de replay aceitável (por exemplo, 5 minutos / 300 segundos) e se confere com o valor `t=` de `X-OxidStore-Signature`.
3. Compare o digest hexadecimal `v1=` com uma função de comparação em **tempo constante**.
4. Guarde o `X-OxidStore-Event-Id` para tornar o seu handler idempotente diante de retentativas ou reenvios manuais.

### Node.js / TypeScript {#node-js-typescript}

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

### Python {#python}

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

### Rust {#rust}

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

## 5. Entrega, Retentativas e Proteção contra SSRF {#_5-delivery-retries-ssrf-protection}

- **Critério de sucesso:** qualquer resposta HTTP `2xx` em até **10 segundos**.
- **Sem redirecionamentos:** respostas `3xx` nunca são seguidas e são registradas como tentativas com falha.
- **Backoff exponencial:** as entregas com falha são tentadas de novo, até **5 tentativas**, com atrasos exponenciais: `30s`, `60s`, `120s`, `240s`. Depois que a 5ª tentativa falha, a entrega passa para `failed` e pode ser reenviada manualmente a partir do log de entregas.
- **Segurança contra reinicializações e concorrência:** o worker em segundo plano usa `FOR UPDATE SKIP LOCKED` do PostgreSQL com um lease de processamento de 2 minutos. Várias instâncias do OxidStore podem rodar ao mesmo tempo sem entregas duplicadas, e qualquer lease em andamento abandonado por uma queda é recuperado automaticamente.
- **Proteção contra SSRF:** tanto a validação da assinatura quanto o resolvedor HTTP no momento da entrega rejeitam loopback (`127.0.0.0/8`, `::1`, `localhost`), redes privadas RFC 1918 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local/metadados de nuvem (`169.254.0.0/16`, `fe80::/10`), CGNAT e endereços IPv6 não globais, **inclusive depois da resolução de DNS**, com proxies desativados.
- **Exceção para desenvolvimento local:** defina `WEBHOOKS_ALLOW_PRIVATE_TARGETS=true` para permitir destinos de loopback ou de rede privada durante testes locais. Essa configuração vem **desligada** (`false`) por padrão e deve continuar desativada em produção.

---

## 6. API Admin e Ferramentas MCP {#_6-admin-api-mcp-tools}

Todos os endpoints `/api/v1/admin/webhooks` exigem um usuário autenticado com o papel **`admin`** (contas `operator` recebem HTTP `403 Forbidden`).

| Método | Caminho | Descrição |
| :--- | :--- | :--- |
| `GET` | `/api/v1/admin/webhooks` | Lista todas as assinaturas de webhook (sem segredos de assinatura) |
| `POST` | `/api/v1/admin/webhooks` | Cria uma assinatura (devolve o `signing_secret` uma única vez) |
| `GET` | `/api/v1/admin/webhooks/events` | Lista os nomes dos eventos de domínio suportados |
| `GET` | `/api/v1/admin/webhooks/{id}` | Obtém uma única assinatura |
| `PATCH` | `/api/v1/admin/webhooks/{id}` | Atualiza `url`, `events`, `description` ou `is_active` |
| `DELETE` | `/api/v1/admin/webhooks/{id}` | Exclui uma assinatura e o seu histórico de entregas |
| `POST` | `/api/v1/admin/webhooks/{id}/test` | Envia um evento `webhook.test` imediatamente |
| `POST` | `/api/v1/admin/webhooks/{id}/rotate-secret` | Rotaciona o segredo de assinatura (devolve o novo `signing_secret` uma única vez) |
| `GET` | `/api/v1/admin/webhooks/deliveries` | Log de entregas paginado (`subscription_id`, `status`, `event_type`, `page`, `per_page`) |
| `GET` | `/api/v1/admin/webhooks/{id}/deliveries` | Log de entregas paginado de uma assinatura |
| `POST` | `/api/v1/admin/webhooks/deliveries/{delivery_id}/redeliver` | Reenvia um evento manualmente |

### Ferramentas MCP (escopo `webhooks`) {#mcp-tools-webhooks-scope}

- `list_webhooks`: lista as assinaturas sem expor os segredos.
- `create_webhook`: cria uma assinatura e devolve o `signing_secret` de uso único.
- `delete_webhook`: exclui uma assinatura pelo UUID.
