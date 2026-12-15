# Guia de Plugins WebAssembly (`.oxid`) {#webassembly-plugins-guide-oxid}

O **OxidStore** permite estender pagamentos, cálculo de frete e armazenamento de mídia sem modificar nem recompilar o core em Rust. Cada plugin roda dentro de um sandbox isolado do **Extism (WebAssembly)** e pode ser escrito em qualquer linguagem que compile para Wasm com um PDK do Extism (Rust, Go, TypeScript, Zig etc.).

Veja um exemplo completo, pronto para produção, em [`examples/plugin-s3-storage/`](https://github.com/oxid-store/oxid-store/tree/main/examples/plugin-s3-storage).

---

## 1. Anatomia de um pacote `.oxid` {#_1-anatomy-of-an-oxid-package}

Um arquivo `.oxid` é um arquivo `.zip` padrão com estes arquivos na raiz:

```text
my-plugin.oxid (ZIP)
├── manifest.json
├── plugin.wasm
└── AGENTS.md      (optional)
```

O `AGENTS.md` (máx. 64 KB) ensina desenvolvedores e agentes de IA a integrar o plugin, por exemplo em uma storefront. O Admin o mostra no card do plugin. Tokens MCP com o escopo `plugins` podem lê-lo, para plugins ativos, como o recurso `oxidstore://plugins/agents/{slug}`. É conteúdo de terceiros: revise-o antes de ativar o plugin.

### Exemplo de `manifest.json` {#example-manifest-json}

```json
{
  "slug": "s3-storage",
  "category": "storage",
  "min_oxidstore_version": "0.0.3-alpha",
  "name": "S3 / R2 / MinIO Storage",
  "version": "0.1.0",
  "type": "storage",
  "description": "Stores media assets in any S3-compatible bucket (AWS S3, Cloudflare R2, MinIO, RustFS).",
  "permissions": ["s3.amazonaws.com"],
  "config_schema": [
    { "key": "endpoint", "label": "S3 Endpoint", "type": "text", "required": true },
    { "key": "bucket", "label": "Bucket", "type": "text", "required": true },
    { "key": "region", "label": "Region", "type": "text", "required": true },
    { "key": "access_key_id", "label": "Access Key ID", "type": "text", "required": true },
    { "key": "secret_access_key", "label": "Secret Access Key", "type": "secret", "required": true },
    { "key": "public_base_url", "label": "Public Base URL", "type": "text", "required": true }
  ]
}
```

> **Segurança:** toda configuração de plugin salva é criptografada em repouso no PostgreSQL com **AES-256-GCM**.
> Para plugins `storage`, o host extraído de `config.endpoint` é adicionado automaticamente aos hosts permitidos do sandbox do Extism, de modo que endpoints MinIO/RustFS em hospedagem própria funcionem sem esforço.

---

## 2. Tipos de plugin (`type`) {#_2-plugin-types-type}

### `storage` — Armazenamento de mídia {#storage-media-storage}
Funções Wasm exportadas:
- `upload_object(input_json) -> output_json`
  - **Entrada:** `{ "key": "products/...", "content_type": "image/webp", "data_base64": "...", "config": { ... } }`
  - **Saída:** `{ "key": "...", "url": "https://cdn.example.com/..." }`
- `delete_object(input_json) -> output_json`
  - **Entrada:** `{ "key": "...", "config": { ... } }`
  - **Saída:** `{ "deleted": true }`

### `payment` — Gateways de pagamento {#payment-payment-gateways}
Funções Wasm exportadas:
- `create_payment(input_json) -> output_json` — cria uma cobrança e devolve `external_id`, `status` e o `payload` exibido na tela de checkout.
- `handle_webhook(input_json) -> output_json` — valida e traduz os webhooks recebidos em `POST /api/v1/webhooks/plugins/{slug}` em uma `action`: `mark_paid`, `mark_canceled`, `refunded` (o gateway devolveu o dinheiro, por exemplo em um reembolso feito no painel dele: o core registra um reembolso concluído com o que sobrou do pedido), `chargeback_opened` (o cliente contestou a cobrança: o core registra um reembolso pendente para o dono da loja encerrar quando a contestação terminar) ou `ignore`. O core ignora um aviso que não muda nada, então um aviso repetido é seguro.

`create_payment` recebe `{ "order": { "order_id", "order_number", "total_cents", "currency",
"customer_email", "customer_name", "customer_document", "payment_method", "today" }, "config" }`.
`today` é `YYYY-MM-DD` (um plugin não tem relógio), usado para datas de vencimento.

Dois campos opcionais no manifest dizem ao checkout o que perguntar ao cliente:

- `"payment_methods": ["pix", "boleto", "credit_card"]`: as formas de pagamento que o plugin oferece. O
  checkout as exibe, e a escolha chega como `order.payment_method`. Sem o campo, o plugin tem uma única
  forma de pagamento e `payment_method` é `null`.
- `"requires_document": true`: o gateway precisa do nome e do CPF ou CNPJ do pagador. O core confere os
  dígitos e envia `customer_name` e `customer_document` (somente dígitos); sem o campo, ambos são
  `null`. São dados pessoais: não os registre em log. Eles são apagados junto com a conta do cliente.

- `"card_form": { "when": { "setting": "card_checkout", "equals": "own_form" } }`: o plugin pode receber o
  cartão digitado no checkout em vez de enviar o cliente para a página do gateway. Exige
  `credit_card` em `payment_methods`. O `when` liga o formulário a um campo `select` do `config_schema`,
  de modo que o dono da loja escolhe; sem `when`, o formulário fica sempre ativo. Com o formulário ativo,
  um pagamento `credit_card` chega com `order.card` (`holder_name`, `number`, `expiry_month` como `MM`,
  `expiry_year` como `YYYY`, `cvv`), conferido pelo core, mais `order.remote_ip` (o endereço do cliente,
  que alguns gateways pedem) e `order.payer_address` (`zip`, `number`, `phone`). **Nunca armazene,
  registre em log nem devolva o cartão**, nem mesmo parte dele: ele só existe durante o `create_payment`.
  Guarde o token que o gateway devolve, nunca o cartão. O core recusa um cartão para um plugin sem o
  formulário.
- **Assinaturas com cartão salvo:** quando o cliente concorda, o pagamento com cartão chega com
  `order.save_card: true`. Devolva o token do gateway como `card_token`, ao lado de `payload` (nunca
  dentro dele: o cliente vê o payload). O core o guarda criptografado e, um dia antes de cada renovação,
  chama `create_payment` com `order.card_token`, sem `card`, e com o `remote_ip` de onde o cliente
  concordou. Ele tenta uma vez; após uma recusa, o cliente paga pela página do pedido. Sem token, as
  renovações continuam manuais.

- **Campos de cartão do gateway (`card_token_form`):** `"card_token_form": { "provider": "mercadopago",
  "public_key_setting": "public_key" }`: o checkout carrega o script desse provedor, o cartão é digitado
  nos campos dele e um pagamento `credit_card` chega com `order.gateway_card` (`token`, de uso único, e
  `brand`). O cartão nunca chega à loja. Só são aceitos provedores que a loja conhece (hoje
  `mercadopago`); o campo da chave pública não pode ser segredo. Não declare `card_form` junto. Com
  `"requires_address": true`, `order.payer_address` leva também `street`, `district`, `city` e `state`
  do endereço de entrega. Ainda não há cartão salvo com este formulário. Requer a OxidStore 0.0.19-beta.
- **Parcelamento no cartão (installments):** o dono da loja define as regras no Admin (faixas de parcelas
  com uma taxa para o cliente); o core confere o número que o cliente escolheu e calcula cada valor.
  Um pagamento `credit_card` chega com `order.installments` (1 = à vista; ausente em cores mais antigos,
  trate como 1) e `order.installment_fee_cents`. `order.total_cents` é o valor a cobrar: ele **já inclui
  a taxa**, então cobre-o como está, dividido em `order.installments`. Nunca some nem recalcule uma taxa.
  Para outras formas de pagamento, `installments` é sempre 1. O total do pedido guardado pela loja inclui
  a taxa, então reembolsos, relatórios e o dashboard batem com o que foi cobrado.
- `"supports_installments": true`: o plugin divide uma cobrança no cartão em `order.installments`. **O
  core só oferece parcelamento quando um plugin de pagamento ativo que tem `credit_card` declara isso.**
  Sem a declaração, a storefront mostra só 1x, o Admin avisa o dono da loja e o core recusa
  `installments` maior que 1 no checkout e em `POST /orders/{id}/pay` (400), para que um cliente nunca
  pague uma taxa por uma divisão que o plugin ignoraria. Declare apenas se o plugin realmente cobra o
  cartão em `order.installments` parcelas para `order.total_cents`, e continue lendo `order.installments`
  como 1 quando ele estiver ausente. Exige `credit_card` em `payment_methods` e só serve para plugins
  `payment` (caso contrário, o pacote é recusado). Cores que não conhecem o campo o ignoram e nunca
  enviam parcelas, então o plugin continua funcionando neles.

Exportação opcional:

- `refund_payment(input_json) -> output_json` — devolve o dinheiro de um pedido pago por meio do plugin.
  - **Entrada:** `{ "refund_id": "uuid", "payment_external_id": "...", "order_number": "...", "amount_cents": 1500, "installments": 1, "order_total_cents": 9990, "currency": "BRL", "config": { ... } }`
    (`installments` e `order_total_cents` servem para gateways que reembolsam um plano de cartão como um
    todo; cores mais antigos não os enviam.)
  - **Saída:** `{ "status": "completed" | "pending" | "failed", "external_id": "...", "error": "..." }`
  - Envie `refund_id` ao gateway como chave de idempotência.
  - Se a chamada falhar ou não der uma resposta válida, o reembolso fica **pendente** e o valor continua
    reservado. O dono da loja confere o gateway e o encerra manualmente. Ele nunca é repetido
    automaticamente.
  - Sem essa exportação, o dono da loja faz o reembolso no gateway e registra um reembolso manual.

### `shipping` — Cotações de frete {#shipping-shipping-rates}
Funções Wasm exportadas:
- `calculate_rates(input_json) -> output_json` — recebe CEP de origem/destino, dimensões/pesos dos itens e `config`, e devolve as opções de frete disponíveis com preço em centavos inteiros (`price_cents`) e prazos de entrega estimados.

---

### `address` — Consulta de CEP {#address-postal-code-lookup}
Função Wasm exportada:
- `lookup_address(input_json) -> output_json`
  - **Entrada:** `{ "zip": "01310-100", "config": { ... } }`
  - **Saída:** `{ "zip", "street", "complement", "neighborhood", "city", "state" }`, ou `null` quando não encontrado.

Rota pública: `GET /api/v1/storefront/address/{zip}`. Responde o plugin `address` ativo atualizado mais recentemente.

---

### `email` — Envio de e-mail {#email-e-mail-delivery}

Use para APIs de fornecedores (Amazon SES, Resend, SendGrid, ...). SMTP simples não precisa de plugin. O
plugin `email` ativo atualizado mais recentemente substitui o SMTP.

- `send_email(input_json) -> output_json`
- Entrada: `{ "to", "subject", "text", "html", "from_email", "from_name", "amz_date", "date_stamp", "config" }`.
  `text` sempre está presente. `html` é a mesma mensagem com o logo e a cor da loja; envie os dois quando
  o provedor permitir e use `text` como alternativa quando `html` estiver ausente (cores mais antigos não
  o enviam). `from_email` e `from_name` são o remetente definido no Admin e podem ser `null`. Um plugin
  não tem relógio: `amz_date` (`20260101T120000Z`) e `date_stamp` (`20260101`) informam o horário para
  requisições que precisam ser assinadas, como o Amazon SES.
- Saída: `{ "ok": true }`, ou `{ "ok": false, "error": "reason" }`.

Declare o host da API em `permissions`. As mensagens podem conter códigos de login e links de redefinição
de senha: nunca registre a entrada em log.

---

### `ai` — Provedores de IA {#ai-ai-providers}

Conecta o Admin a um provedor de IA usando a conta do próprio dono da loja. O plugin `ai` ativo
atualizado mais recentemente responde.

O core sempre faz a requisição ao provedor, nunca o navegador. Guarde a chave de API do dono como um
campo secreto no `config_schema` (`"type": "secret"` ou `"secret": true`): ela é armazenada criptografada
em repouso e nunca é devolvida ao navegador.

Se o plugin expõe um campo `endpoint` no `config_schema`, o core extrai automaticamente o host dele e o
adiciona aos hosts permitidos do sandbox do Extism, de modo que servidores compatíveis com a OpenAI
(inclusive modelos locais) funcionem sem alterar o manifest.

Uma chamada `chat` pode durar até 120 segundos; as demais chamadas de plugin são interrompidas após 10 segundos.

Função Wasm exportada:

- `chat(input_json) -> output_json`

**Exemplo de entrada:**

```json
{
  "config": {
    "api_key": "sk-...",
    "model": "gpt-4o-mini",
    "endpoint": "https://api.openai.com/v1"
  },
  "system": "You are a helpful store assistant.",
  "messages": [
    { "role": "user", "content": "How many orders do we have?" }
  ],
  "tools": [
    {
      "name": "get_dashboard_stats",
      "description": "Returns current store metrics.",
      "input_schema": { "type": "object", "properties": {} }
    }
  ],
  "max_tokens": 1024
}
```

Uma mensagem do assistente também pode carregar `provider_data`: qualquer coisa que o provedor precise
receber de volta nos turnos seguintes (por exemplo, seus blocos de conteúdo originais). O core e o Admin
a guardam e a devolvem sem alterações. Espera-se também que uma resposta de `chat` caiba em `max_tokens`,
16000 no chat do Admin.

Cada item de `messages` tem `role` (`"user"`, `"assistant"` ou `"tool"`), `content`, `tool_calls`
opcional (somente em mensagens `"assistant"`) e `tool_call_id` opcional (somente em mensagens `"tool"`).

**Exemplo de saída (chamada de ferramenta):**

```json
{
  "message": {
    "role": "assistant",
    "content": "",
    "tool_calls": [
      {
        "id": "call_1",
        "name": "get_dashboard_stats",
        "arguments": {}
      }
    ]
  },
  "stop": "tool_use",
  "usage": {
    "input_tokens": 142,
    "output_tokens": 28
  }
}
```

**Exemplo de saída (resposta final):**

```json
{
  "message": {
    "role": "assistant",
    "content": "You have 12 orders."
  },
  "stop": "end",
  "usage": {
    "input_tokens": 210,
    "output_tokens": 14
  }
}
```

`stop` deve ser `"end"`, `"tool_use"` ou `"max_tokens"`. Quando o provedor rejeita ou falha na
requisição, devolva `{ "error": "clear reason" }`; o core o transforma em um erro legível. Nunca registre
em log a chave de API nem dados de clientes.

---

### `integration` — ERPs, transportadoras, CRMs e automações {#integration-erps-carriers-crms-and-automations}

Reage à loja e pede que ela faça um conjunto limitado de alterações. Nunca toca no banco de dados.
Exemplo: [`examples/plugin-hello-integration/`](https://github.com/oxid-store/oxid-store/tree/main/examples/plugin-hello-integration).

```json
{
  "type": "integration",
  "permissions": ["api.carrier.example"],
  "integration": {
    "events": ["order.paid", "return.updated"],
    "webhooks": true,
    "schedule_minutes": 30,
    "actions": ["upsert_shipment", "update_return"],
    "order_details": true,
    "invoice_data": false
  }
}
```

| Campo | Significado |
| :--- | :--- |
| `events` | [Eventos de domínio](./WEBHOOKS_GUIDE.md) entregues a `on_event`. `*` significa todos. |
| `webhooks` | Aceita chamadas de entrada em `on_webhook`. |
| `schedule_minutes` | Chama `on_schedule` nesse intervalo (5 a 10080). |
| `actions` | As únicas ações que o plugin pode devolver. |
| `order_details` | Adiciona o pedido, com e-mail do cliente e endereço de entrega, aos eventos sobre um pedido. |
| `invoice_data` | Adiciona `invoice_data` aos eventos sobre um pedido: tudo o que uma nota fiscal precisa, inclusive o CPF ou CNPJ. É uma permissão separada. |
| `oauth_callback` | O endereço do webhook também responde `GET`, para a volta de uma autorização OAuth. Exige `webhooks`. |

Exporte uma função para cada recurso que você declarar. O dono da loja revisa eventos, ações e acesso a
dados na instalação, e de novo quando uma atualização pede mais.

- `on_event`
  - **Entrada:** `{ "event": { "id", "type", "created_at", "entity_type", "entity_id", "data" }, "order": { ... }, "config": { ... } }`
  - **Saída:** `{ "ok": true, "actions": [ ... ] }`. Com `"ok": false` e `"error"`, o evento é
    repetido até 5 vezes, com intervalos crescentes.
    Um `"note"` opcional (até 500 caracteres, sem dados pessoais) aparece junto do evento na página do
    plugin no Admin.
  - A entrega é **pelo menos uma vez**. Faça suas ações serem seguras para repetição.
- `on_webhook`, chamado por `POST /api/v1/webhooks/plugins/{slug}`
  - **Entrada:** `{ "headers": { ... }, "query": { ... }, "body": "raw text", "config": { ... } }`
  - **Saída:** `{ "ok": true, "status": 200, "response": { ... }, "actions": [ ... ] }`
  - O endereço é público. **Verifique o remetente** (assinatura ou segredo) e responda
    `{ "ok": false, "status": 401 }` quando não bater. Nenhuma ação é executada nesse caso.
- `on_schedule`
  - **Entrada:** `{ "now": "RFC 3339", "last_run_at": "RFC 3339 or null", "config": { ... } }`
  - **Saída:** `{ "actions": [ ... ] }`

Ações (no máximo 50 por chamada; cada uma é validada e gravada no log de auditoria):

| `type` | Campos | Efeito |
| :--- | :--- | :--- |
| `upsert_shipment` | `order_id`, `carrier`, `tracking_code?`, `tracking_url?`, `status?`, `external_id?` | Cria um envio ou atualiza o que tem o mesmo `external_id` ou código de rastreio. `shipped` e `delivered` movem o pedido. |
| `update_return` | `return_id`, `return_code?`, `return_url?`, `status?` | Adiciona dados de logística reversa. O único status que um plugin pode definir é `received`. |
| `set_order_external_id` | `order_id`, `external_id` | Guarda o id do pedido no seu sistema. |
| `set_variant_stock` | `sku`, `stock_quantity` | Define o estoque físico. |
| `upsert_product` | `sku`, `title?`, `parent_sku?`, `variant_title?`, `price_cents?`, `cost_cents?`, `ncm?`, `gtin?`, `weight_grams?`, `length_cm?`, `width_cm?`, `height_cm?` | SKU conhecido: atualiza preço, custo, GTIN, peso, medidas e o NCM do produto; títulos, descrição e situação ficam como estão na loja. SKU novo (exige `price_cents`): entra no produto do seu `parent_sku`, ainda sem estoque; senão cria um produto em **rascunho** (exige `title`). Preço zero é recusado; medida zero é ignorada. |
| `record_invoice` | `order_id`, `status`, `number?`, `series?`, `access_key?`, `danfe_url?`, `xml_url?` | Grava a nota fiscal do pedido (veja abaixo). |

Não existe ação que movimente dinheiro, aprove uma devolução ou publique um produto. Uma variante nova de um
produto já publicado aparece junto dele, sem estoque. Só `upsert_product`
altera preços, e o dono a aprova como qualquer outra ação. Uma ação recusada é
registrada em log e exibida junto com o evento na página do plugin no Admin. Cada chamada tem os mesmos
limites de tempo e memória que todo plugin (10 segundos, 64 MB).

#### Notas fiscais (`invoice_data` e `record_invoice`)

A loja nunca emite notas fiscais. O plugin leva o pedido ao ERP e grava a nota de volta. Com
`invoice_data`, um evento sobre um pedido traz:

```json
{
  "invoice_data": {
    "order_id": "…", "order_number": "OX-…", "status": "paid", "created_at": "…", "currency": "BRL",
    "customer": { "name": "…", "email": "…", "document": "52998224725" },
    "shipping_address": { "recipient_name": "…", "phone": "…", "street": "…", "number": "…",
      "complement": "…", "neighborhood": "…", "city": "…", "state": "…", "zip": "…", "country": "…" },
    "payment_method": "pix", "installments": 1, "installment_fee_cents": 0,
    "subtotal_cents": 9980, "shipping_cents": 1500, "discount_cents": 0, "total_cents": 11480,
    "items": [{ "sku": "…", "title": "…", "quantity": 2, "unit_price_cents": 4990,
      "ncm": "61091000", "gtin": "7891234567895", "digital": false }],
    "invoice": null
  }
}
```

- `document` é `null` quando o pedido não tem documento. Ligue **Pedir CPF/CNPJ em todo checkout** nas configurações.
- Um plugin que já foi aprovado só com `order_details` continua sem o documento: a atualização que pede `invoice_data` fica desligada até o dono aprovar.
- Um plugin com `invoice_data` só alcança os hosts que o dono aprovou, e não pode usar padrões como `*.example.com`.
- `record_invoice`: `status` é `pending`, `authorized`, `rejected` ou `canceled`. `authorized` exige `number` e `access_key` (44 caracteres). Os links precisam ser `https://`. Um campo omitido mantém o valor salvo e um texto vazio o apaga; um `number` ou `access_key` diferente é outra nota e começa em branco. Repetir os mesmos dados não muda nada. Uma nota autorizada ou cancelada não volta a pendente. O cliente vê a nota e recebe um e-mail quando ela é autorizada.

#### Autorização OAuth (`oauth_callback`)

Cadastre `https://SUA-LOJA/api/v1/webhooks/plugins/{slug}` como URL de redirecionamento no serviço.
A volta do navegador chega em `on_webhook` com `"method": "GET"` e os parâmetros em `query`
(chamadas normais chegam com `"method": "POST"`). O endereço é público: **confira o `state`** contra
um valor que só o dono conhece, antes de trocar o código. Ações devolvidas a um `GET` são ignoradas.
Guarde os tokens em chaves de armazenamento que começam com `secret:`: elas são cifradas no banco.

## 3. Compilando o plugin de exemplo (Rust + Docker) {#_3-compiling-the-example-plugin-rust-docker}

Você pode compilar `examples/plugin-s3-storage/` sem instalar o Rust na sua máquina:

```bash
docker run --rm \
  -v "$(pwd)/examples/plugin-s3-storage:/work" \
  -w /work \
  rust:1.85-slim bash -c "
    rustup target add wasm32-unknown-unknown &&
    cargo build --release --target wasm32-unknown-unknown
  "

cd examples/plugin-s3-storage
cp target/wasm32-unknown-unknown/release/plugin_s3_storage.wasm plugin.wasm
zip -j s3-storage.oxid manifest.json plugin.wasm
```

## Armazenamento do plugin (plugins `integration`) {#plugin-storage-integration-plugins}

Um plugin `integration` pode guardar os próprios dados (uma fila de trabalho, um cursor, um cache) sem
tocar no banco de dados. Peça isso no `manifest.json`; o dono da loja revisa na instalação e quando uma
atualização o adiciona:

```json
{ "capabilities": { "storage": { "max_kb": 512 } } }
```

`max_kb` é a cota do plugin (padrão 1024, no máximo 10240). O core adiciona quatro funções de host no
namespace padrão `extism:host/user`. Entradas e saídas são texto, e toda resposta é JSON com
`"ok": true` ou `"ok": false` e um `"error"`:

| Função | Entrada | Resposta |
| :--- | :--- | :--- |
| `store_get` | a chave | `{"ok": true, "value": ...}` (`null` se não existir) |
| `store_set` | `{"key": "...", "value": ...}` | `{"ok": true}` |
| `store_delete` | a chave | `{"ok": true, "removed": true}` |
| `store_list` | um prefixo de chave, ou vazio | `{"ok": true, "items": [{"key", "value"}]}` (os primeiros 200) |

```rust
#[host_fn]
extern "ExtismHost" {
    fn store_get(key: String) -> String;
    fn store_set(body: String) -> String;
}
```

- As chaves têm de 1 a 120 caracteres: letras, dígitos e `: _ . - /`. Um valor tem no máximo 64 KB e um
  plugin guarda no máximo 2000 chaves, dentro da sua cota.
- Uma execução faz no máximo 500 chamadas de armazenamento. Ao passar de um limite, a resposta é
  `"ok": false`, não uma falha.
- Os dados pertencem ao plugin e nunca ficam visíveis para outro plugin. São apagados junto com o plugin.
- Cada execução que grava adiciona uma linha ao Log de Auditoria (`plugin_data.write`, com o número de
  gravações).
- Só plugins `integration` podem usar. Sem a capability, as funções não existem, então um módulo que as
  importa falha ao carregar.

Um exemplo funcional que executa cada caso (leitura, gravação, listagem, exclusão e os limites) é o
[`oxid-store-plugin-storage-demo`](https://github.com/oxid-store/oxid-store-plugin-storage-demo).

### Mudando o formato dos seus dados (`data_version`) {#changing-the-format-of-your-data-data-version}

Quando uma nova versão guarda os dados de outra forma, aumente `data_version` no manifest (vale `1`
quando ausente) e exporte `migrate`. Exige `capabilities.storage`.

```json
{ "version": "1.1.0", "data_version": 2, "capabilities": { "storage": { "max_kb": 256 } } }
```

- `migrate`
  - **Entrada:** `{ "from": 1, "to": 2, "config": { ... } }`
  - **Saída:** `{ "ok": true }`, ou `{ "ok": false, "error": "reason" }`. Use as mesmas funções `store_*`
    para ler e gravar seus dados.
- Em uma atualização que aumenta `data_version`, o core copia os dados do plugin, coloca os arquivos
  novos em uso e chama `migrate`. Se falhar, os dados e os arquivos da versão anterior voltam e a
  atualização é recusada com o seu motivo. Nada fica pela metade.
- Uma instalação nova não chama `migrate`: crie os dados no formato mais novo desde o início.
- Voltar para uma versão com `data_version` mais antigo só é possível pela aba Versões, com a cópia
  feita antes da atualização, e substitui os dados atuais depois que o dono da loja confirma.
- O core mantém as três cópias mais recentes. Expanda primeiro e remova depois: continue lendo o formato
  antigo por uma versão para que um rollback não perca dados.

## Lendo dados da loja (plugins `integration`) {#reading-store-data-integration-plugins}

Um plugin nunca recebe SQL nem uma conexão com o banco de dados. Ele pede uma **capability de leitura**
no manifest, o dono da loja aprova na instalação, e o core expõe uma função de host que devolve uma
visão pronta dos dados.

```json
"capabilities": { "read": ["orders", "products"] }
```

| Recurso | Função de host | O que devolve |
| :--- | :--- | :--- |
| `carts` | `read_carts` | Carrinhos abandonados de clientes que aceitaram receber marketing |
| `orders` | `read_orders` | Pedidos e seus itens, sem dados pessoais |
| `products` | `read_products` | Produtos e variações, inclusive rascunhos, sem o custo |

Declare apenas os tipos que você usa: um módulo que importa a função de um tipo não declarado é
recusado.

`read_carts` recebe `{"idle_minutes": 60, "limit": 50}` (ambos opcionais; de 1 a 43200 minutos e de 1 a
100 carrinhos) e devolve `{"ok": true, "carts": [...]}`. Cada carrinho tem `cart_id`, `customer` (`id`,
`name`, `email`), `currency`, `last_activity_at`, `subtotal_cents` e `items` (`sku`, `product`,
`variant`, `quantity`, `unit_price_cents`), com a atividade mais recente primeiro.

### `read_orders` e `read_products`

As duas recebem `{"limit": 50, "cursor": "..."}` (ambos opcionais; de 1 a 100 registros) e devolvem
`{"ok": true, "orders": [...], "next_cursor": "...", "has_more": false}` (`products` em
`read_products`), do mais antigo para o mais novo. Uma página também fecha antes quando os registros
passam de 256 KB, então confie em `has_more`, não na quantidade de registros.

- `next_cursor` é a posição depois do último registro recebido. Guarde (por exemplo com `store_set`) e
  envie na próxima vez para receber só os registros mais novos. Quando não há nada novo, o mesmo cursor
  volta. Trate como um texto opaco.
- A ordem é a da data de criação, então uma mudança em um registro antigo não aparece de novo. Para
  mudanças em pedidos, assine os eventos `order.*`. Um registro salvo no exato momento da leitura pode
  ficar de fora: percorra desde o início de vez em quando se você precisa de todos.
- Um pedido tem `order_id`, `order_number`, `status`, `customer_id` (nulo para visitante),
  `payment_method`, `subtotal_cents`, `shipping_cents`, `discount_cents`, `installment_fee_cents`,
  `total_cents`, `created_at`, `updated_at`, `item_count` e `items` (no máximo 200: `variant_id`,
  `product_id`, `sku`, `title`, `quantity`, `unit_price_cents`). **Não** tem nome, e-mail, endereço,
  documento, código de cupom nem dados de pagamento. Se você precisa do endereço de um pedido sobre o
  qual é avisado, use `order_details` nos eventos, que o dono da loja aprova à parte.
- Um produto tem `product_id`, `title`, `slug`, `brand`, `status`, `product_type`, `price_on_request`,
  `created_at`, `updated_at`, `variant_count` e `variants` (no máximo 200: `variant_id`, `sku`,
  `title`, `gtin`, `price_cents`, `compare_at_price_cents`, `stock_quantity`). O custo nunca vai.
- Todos os valores são centavos inteiros.

```rust
#[host_fn]
extern "ExtismHost" {
    fn read_orders(input: String) -> String;
}
```

### Regras

Quem aplica é o core, não o plugin.

Para `read_carts`:

- Somente clientes com o **aceite de marketing da conta** ligado. Ele vem desligado; o cliente liga no
  cadastro, no checkout ou na página da conta, e pode retirar quando quiser. A escolha de cookies não
  conta. Uma caixa marcada por um visitante só vale depois que o e-mail é comprovado. O cadastro com
  senha não verifica o e-mail: se o seu plugin envia mensagens, inclua um jeito de parar de recebê-las.
- Somente contas de clientes ativas com itens no carrinho. Contas excluídas nunca aparecem.

Para todos os tipos:

- A leitura conta para o mesmo limite de 500 chamadas de host por execução que o armazenamento.
- Cada tipo é uma permissão própria (`capability:read:carts`, `capability:read:orders`,
  `capability:read:products`), listada em linguagem simples na tela de aprovação. Uma atualização que
  adiciona uma precisa de nova aprovação e deixa o plugin desligado até recebê-la.
- Cada execução que lê gera uma entrada no Audit Log (`plugin_data.read`) com a quantidade de registros
  de cada tipo.

Acesso de leitura mais um host externo em `permissions` permite que um plugin envie esses dados para
fora. O dono da loja vê as duas permissões juntas, então aprove-as somente para um plugin em que você
confia.

## Requisições de saída {#outbound-requests}

O núcleo faz toda requisição HTTP que o plugin pede (o `http::request` normal do PDK; nada muda no
seu código) e aplica estas regras:

- Só os hosts de `permissions` (e, em plugins `storage`, `email` e `ai`, o host de
  `config.endpoint`). Endereços de metadata de nuvem são sempre recusados.
- Um redirecionamento só é seguido para um host liberado. Um `307` ou `308` de uma requisição com
  corpo não é seguido: o plugin recebe essa resposta.
- Um plugin com `capabilities.read` só alcança hosts que o dono aprovou. Ligar o plugin aprova os
  hosts do manifest, e uma atualização que acrescenta um host o desliga até o dono ligar de novo.
  Esse plugin precisa escrever cada host: padrões como `*.example.com` são recusados.
- Cada requisição é registrada com host, porta, método, função, tamanhos, status HTTP e se foi
  enviada, bloqueada ou falhou. Caminho, query, cabeçalhos e corpo nunca são registrados. O dono vê
  isso na página do plugin, em `GET /api/v1/admin/plugins/{slug}/outbound` e na ferramenta MCP
  `list_plugin_outbound`. Os registros ficam por 90 dias.

### Testando a versão nova antes de ela substituir a atual (`self_test`) {#testing-a-new-version-self-test}

Exporte `self_test` para se conferir antes de a atualização assumir. Com o plugin ligado e os campos
obrigatórios preenchidos, o núcleo o chama no pacote novo, antes de gravar qualquer coisa, com
`{"config": {...}}`. Responda `{"ok": true}`. Qualquer outra resposta (`{"ok": false, "error": "..."}`),
um erro ou o tempo limite (10 segundos) recusa a atualização, e a versão em uso continua.

- Não cobre, envie nem crie nada: use uma chamada só de leitura, como conferir a chave da API.
- Dados da loja e armazenamento do plugin não estão disponíveis: `store_*` e `read_*` respondem com erro.
- A rede só alcança hosts que a versão em uso já usa. Um host acrescentado pela atualização ainda não
  foi aprovado, então não o chame aqui.
- Um plugin sem `self_test` é conferido apenas pelas funções que precisa exportar, como antes.

## Escrevendo um plugin em que o dono da loja possa confiar {#writing-a-plugin-the-owner-can-trust}

O dono da loja aprova seu plugin em uma tela de revisão. Ela lista, em linguagem simples, o que o plugin
pode ver, o que pode guardar, onde aparece no Admin e com quais hosts externos pode se comunicar. Quando
um plugin **lê dados de clientes** e também **tem permissão para um host externo**, a tela mostra um
aviso, porque essa combinação é a forma como dados podem sair da loja. Escreva seu manifest para que a
revisão seja curta e honesta.

- **Peça o mínimo.** Solicite apenas os eventos, ações, recursos de `read` e hosts que você usa hoje.
  Cada permissão extra é uma linha que o dono da loja precisa ler, e uma atualização que adiciona uma
  exige nova aprovação e deixa o plugin desligado até recebê-la.
- **Não peça um host de que não precisa.** Um plugin que lê dados e não tem host não consegue enviá-los
  para fora, e a revisão diz isso. Se você precisa de um host, nomeie somente esse host.
- **Expanda primeiro, remova depois.** Adicione um novo campo ou formato enquanto ainda lê o antigo, e
  remova o antigo em uma versão posterior. Mantenha `data_version` baixo: aumente-o somente quando o
  formato guardado realmente mudar, e faça o `migrate` ser seguro para rodar de novo.
- **Mantenha os dados do próprio plugin pequenos e removíveis.** Apague as entradas de um cliente quando
  receber `customer.deleted` e descarte as entradas de que não precisa mais, para que o dono da loja
  possa atender a um pedido de privacidade sem precisar falar com você.
- **Nunca registre em log o que você leu nem a config.** As mensagens podem conter códigos de login, e
  os dados de carrinho contêm nomes e e-mails.
- **Respeite o aceite.** `read_carts` só devolve clientes que aceitaram, então não guarde os endereços
  para contatar depois: o aceite pode ser retirado. `read_customer_cart` devolve qualquer carrinho e o
  campo `marketing_consent`: não contate nem exporte um cliente quando ele for `false`.
- **Diga isso no README.** Liste cada permissão e por que você precisa dela, para que o dono da loja
  possa compará-la com o que a tela de revisão mostra.

## Quando nenhum plugin está instalado {#when-no-plugin-is-installed}

Uma loja nova não tem plugin algum, e uma loja pode funcionar de propósito sem alguns tipos: um catálogo
em que todo produto é "preço sob consulta" nunca precisa de um plugin de pagamento. Portanto, todo
recurso do core que depende de um plugin precisa ser projetado para o dia em que o plugin estiver
ausente, desligado ou mais antigo que o core. Escreva a resposta para estas perguntas antes de escrever
o recurso:

1. **O que o cliente vê sem plugin?** A opção ou tela fica oculta, não quebrada. Nada de etapa de
   pagamento vazia, linha de frete sem preço ou formulário de cartão sem nada por trás.
2. **Qual é o padrão?** O novo comportamento começa desligado. Sem nenhuma configuração preenchida, a
   loja se comporta como antes de o recurso existir (por exemplo, sem regra de parcelamento, o cartão é
   cobrado em um único pagamento).
3. **O plugin diz que suporta o recurso?** Quando um recurso precisa que o plugin faça a sua parte
   (parcelamento exige que o gateway divida a cobrança), o manifest declara isso e o core só oferece o
   recurso quando o plugin ativo o declara. Um plugin mais antigo, ou de outro autor, nunca deve fazer o
   cliente pagar por algo que ele não vai entregar. O core ignora campos de manifest que não conhece,
   então um campo novo não quebra um core mais antigo.
4. **O que o dono da loja vê?** O Admin explica por que a opção está indisponível ("o plugin de
   pagamento ativo não divide pagamentos no cartão") em vez de escondê-la sem uma palavra.
5. **E se o plugin falhar em tempo de execução?** Um plugin de frete que falha deve deixar o checkout
   utilizável (o plugin devolve o fallback fixo dele, ou o core não mostra nenhuma cotação e avisa), e
   um plugin de pagamento que falha nunca deve deixar um pedido marcado como pago.

Teste o recurso nestes estados: nenhum plugin desse tipo, plugin desligado, plugin sem o novo campo do
manifest e plugin com ele.

## Configurações, segredos e testes {#settings-secrets-and-testing}

- `description` (opcional, no `manifest.json`) é exibida na página do plugin.
- Campos com `"secret": true` ou `"type": "password"` nunca são devolvidos pela API do Admin nem pelo MCP. Voltam como `••••••••`; enviar a máscara mantém o valor salvo.
- Um plugin com um campo `required` vazio não pode ser ativado.
- A aba **Testar** do Admin executa plugins `address`, `shipping`, `email` e `ai` com as configurações salvas.

## 4. Instalando pelo Admin {#_4-installing-via-admin}

1. Abra **Admin → Plugins** (`/admin/plugins`).
2. Escolha seu pacote `.oxid` e revise-o: permissões, funções obrigatórias, SHA-256 e `AGENTS.md`. Nada é gravado até você confirmar. Um pacote sem uma função obrigatória é rejeitado, e uma atualização que muda o tipo ou adiciona um domínio desativa o plugin.
   - Comece um novo plugin a partir do [`oxid-store-plugin-template`](https://github.com/oxid-store/oxid-store-plugin-template).
3. Preencha o formulário de configuração gerado a partir do `config_schema`.
4. Ative o plugin — ele entra em vigor imediatamente, sem reiniciar o servidor.

---

## 5. Categorias, versões e rollback {#_5-categories-versions-and-rollback}

| Campo do manifest | Regra |
| :--- | :--- |
| `version` | Obrigatório, SemVer (`1.2.0`). A mesma versão com conteúdo diferente é recusada. |
| `category` | `payments`, `shipping`, `address`, `storage`, `marketing`, `fiscal` ou `other`. Derivada de `type` quando ausente. |
| `min_oxidstore_version` | Opcional. Cores mais antigos recusam o pacote. Uma pré-release como `0.0.3-alpha` é mais antiga que `0.0.3`. |

- A revisão de instalação diz se o pacote é novo, uma atualização, um downgrade ou uma reinstalação.
- A versão atual e as anteriores são mantidas (5 no total) e podem ser restauradas na aba **Versões**.
- Em uma atualização ou rollback, as configurações atuais prevalecem; as configurações que só a versão de destino conhece voltam do snapshot dela. Um segredo é descartado se a versão de destino não o declara mais como segredo.
- Uma mudança de tipo ou novos domínios, ou configurações obrigatórias vazias, desativam o plugin.
- Os provedores nativos são listados no filtro de categoria **Embutidos**.
