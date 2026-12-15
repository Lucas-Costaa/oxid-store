# OxidStore — Guia de desenvolvimento da Storefront (API headless) {#oxidstore-—-storefront-development-guide-headless-api}

Este guia documenta todas as regras, contratos de endpoint e boas práticas para construir uma Storefront própria (Vue, React, Next.js, Nuxt, Astro, mobile) usando a API headless da **OxidStore**.

---

> **Tema pronto:** o [oxid-store-storefront-template](https://github.com/oxid-store/oxid-store-storefront-template) é um tema escuro completo (Oriental Brutalismo). Envie o `.zip` das releases em **Admin → Vitrine**, ou faça um fork como ponto de partida.

## 1. Regras de ouro (obrigatórias) {#_1-golden-rules-mandatory}

1. **Valores monetários são sempre centavos inteiros (`i64`):** Todo campo `*_cents` (`price_cents`, `compare_at_price_cents`, `subtotal_cents`, `shipping_cents`, `discount_cents`, `total_cents`) é um inteiro em centavos. Nunca envie floats para a API.
   - Exemplo: `$129.90` = `12990`.
2. **Busque as configurações da loja na inicialização:** Chame `GET /api/v1/storefront/settings` para ler `store_name`, `default_locale`, `default_currency`, `accepted_currencies`, `country_code`, `weight_unit` e `dimension_unit`. Use `default_locale` e `default_currency` para formatar os preços dinamicamente.
3. **Estoque realmente disponível:** Sempre confira `variant.available_stock` (`stock_quantity - reserved_quantity`) antes de habilitar o botão de adicionar ao carrinho.
4. **Imagens por variante:** Cada variante pode definir `variant.image_url`. Quando o cliente escolher uma variante com `image_url` não nulo, troque a foto principal do produto por `variant.image_url` (usando `product.images[0].url` como alternativa).
5. **Carrinho anônimo por UUID:** Guarde `cart.id` no `localStorage` ou em um cookie. Quando o cliente fizer login ou se cadastrar, chame `POST /api/v1/storefront/carts/{id}/attach` com o JWT do cliente para vincular o carrinho anônimo à conta dele.
6. **URLs de mídia:** As URLs de imagem em `product.images[].url` e `variant.image_url` podem ser relativas (`/media/...` quando o `local-storage` está ativo) ou absolutas (`https://cdn.example.com/...` quando um plugin Wasm de S3/R2/MinIO está ativo). Suporte as duas formas no seu `<img src>`.

---

## 2. Endpoints públicos da Storefront (`/api/v1/storefront`) {#_2-public-storefront-endpoints-api-v1-storefront}

### Configurações e saúde da loja {#store-settings-health}
- `GET /api/v1/storefront/status` — Retorna o status de saúde/versão da API.
- `GET /api/v1/storefront/settings` — Retorna nome da loja, descrição, e-mail de suporte, locale padrão, moeda padrão, moedas aceitas, país, fuso horário, unidades de medida e `shipping_origin_zip`.
  - `price_request_url`: para onde um produto com `price_on_request: true` envia o cliente (`https://`, `http://`, `mailto:` ou `tel:`, ou `null`). Pode conter os placeholders `{product}` (título), `{url}` (endereço da página do produto) e `{slug}`: substitua-os pelo valor codificado como URL. Um link `mailto:` sem `subject` ou `body` deve receber esses campos preenchidos com o título e o link do produto; um link `wa.me` sem `text` deve receber um. Abra links `http(s)` em uma nova aba com `rel="noopener noreferrer"`. Use o rótulo "Pedir o preço" (ou "Perguntar no WhatsApp" para `wa.me`). Use apenas links `http(s)`, `mailto:` e `tel:`.
  - `whatsapp_number` (antigo): dígitos com código do país. Quando `price_request_url` for `null`, monte `https://wa.me/<number>?text=...` a partir dele.

### Catálogo, coleções e fabricantes {#catalog-collections-manufacturers}
- `GET /api/v1/storefront/collections`
  - Lista todas as coleções/categorias ordenadas por `position`.
- `GET /api/v1/storefront/manufacturers`
  - Lista todos os fabricantes ordenados por `name` (`id`, `name`, `slug`, `logo_url`, `website`). Os IDs de integração do Admin (`external_id`) nunca são expostos.
- `GET /api/v1/storefront/products?search=&collection=&manufacturer=&page=1&per_page=20`
  - Retorna apenas produtos `active`, hidratados com `manufacturer` (e `brand` preenchido com o nome do fabricante), `variants` (incluindo `gtin`, `image_url` e `compare_at_price_cents`; `cost_cents` e `external_id` nunca são expostos), `images` e `collections`.
  - Passe `manufacturer=<slug>` para filtrar por fabricante.
- `GET /api/v1/storefront/products/{slug}`
  - Retorna os detalhes completos de um produto ativo pelo `slug`.

Um produto com `"subscription_only": true` não é vendido avulso: esconda o preço, o estoque e o
botão de compra, e ofereça apenas os planos dele (`GET /subscription-plans`, relacionados por `variant_id`). O carrinho e
o checkout o recusam.

Um produto com `"product_type": "affiliate"` traz `affiliate_url` e uma lista `variants` vazia.
Mantenha o layout, as fotos e a descrição do tema. Na área de compra, substitua o seletor de
quantidade e o botão de carrinho por **Comprar**, apontando para `affiliate_url` com
`rel="sponsored nofollow noopener"`. Use o tipo do produto para escolher essa ação.
Preserve os parâmetros de rastreamento do link. A compra é feita no marketplace.

### Carrinho e cupons {#cart-coupons}
- `POST /api/v1/storefront/carts`
  - Não precisa de corpo: o carrinho sempre usa a moeda da loja. Aceita o `Authorization: Bearer <customer_jwt>` opcional.
- `GET /api/v1/storefront/carts/{id}`
  - Retorna `items`, `items_count`, `subtotal_cents`, `discount_code`, `discount_cents`, `discount_first_order_only`, `discount_max_uses_per_customer` e `total_cents`.
- `POST /api/v1/storefront/carts/{id}/items`
  - Corpo: `{ "variant_id": "<uuid>", "quantity": 1 }`. Valida produto ativo e `available_stock`.
- `PATCH /api/v1/storefront/carts/{id}/items/{item_id}`
  - Corpo: `{ "quantity": 2 }` (`quantity <= 0` remove o item).
- `DELETE /api/v1/storefront/carts/{id}/items/{item_id}`
- `POST /api/v1/storefront/carts/{id}/coupon`
  - Corpo: `{ "code": "WELCOME10" }`. Valida elegibilidade, janela de datas, limite de uso e valor mínimo do pedido.
  - Um cupom pode valer só para a primeira compra (`discount_first_order_only`) ou ter limite por cliente (`discount_max_uses_per_customer`). Este endpoint público nunca consulta um e-mail, então não revela se um endereço já comprou: para um visitante, ele aceita o cupom e o carrinho carrega esses dois campos, para que o tema possa avisar que a verificação acontece no checkout. Com um token de cliente, o histórico do próprio cliente é verificado aqui. O checkout é a verificação final e responde `400` com `this coupon is only for a first purchase`, `you already used this coupon` ou `enter your e-mail to use this coupon`; os temas podem casar esses textos para mostrar os seus próprios.
- `DELETE /api/v1/storefront/carts/{id}/coupon`
- `POST /api/v1/storefront/carts/{id}/attach` *(exige JWT do cliente)*

### Autenticação de clientes {#customer-authentication}
- `POST /api/v1/storefront/auth/register` — `{ "name", "email", "password" }` (mínimo de 8 caracteres) mais `document` (documento fiscal genérico, normalizado sem regras específicas de país) e `phone` opcionais
- `POST /api/v1/storefront/auth/login` — `{ "email", "password" }`
- `GET /api/v1/storefront/auth/me` *(exige `Authorization: Bearer <token>`)*
- `POST /api/v1/storefront/auth/password/forgot` — `{ "email" }`. Sempre responde `{ "ok": true }`.
- `POST /api/v1/storefront/auth/password/reset` — `{ "token", "password" }`. O link funciona uma vez, por 1 hora, e encerra todas as sessões desse usuário.

**Todo tema precisa servir `/account/reset-password?token=...`**: esse é o link que os clientes recebem
por e-mail. Um token de cliente nunca é aceito pela API do Admin, nem mesmo para um usuário administrador.

### Login social (Entrar com Google) {#social-login-sign-in-with-google}

O dono da loja ativa isso no Admin (**Login social**). Até lá, nada disto está ativo e o login com
e-mail e senha funciona como antes. Um tema deve:

1. **Mostrar o botão só quando `GET /api/v1/storefront/settings` tiver `"social_logins": ["google"]`.**
   A lista fica vazia quando o login está desligado, ou sem Client ID ou Client Secret. Uma loja com a
   lista vazia simplesmente não tem botão. A lista não depende de `customer_login_mode`.
2. **Criar um `binding` e então iniciar o login.** O `binding` amarra o login inteiro ao navegador
   que o começou, de modo que um link criado por outra pessoa não consiga logar o seu cliente na conta
   do atacante. Gere-o com uma fonte de aleatoriedade criptográfica (por exemplo, 32 bytes de
   `crypto.getRandomValues`, codificados em base64url: 43 caracteres), guarde-o no `sessionStorage` e
   envie-o duas vezes: no `start` e no `exchange`. Ele precisa ter de 32 a 128 caracteres de `A-Z a-z 0-9 - _`.
   Nunca use `Math.random`, e nunca o coloque na URL da página para a qual você volta.
   `GET /api/v1/storefront/auth/google/start?binding=<binding>&return_to=<url>` responde
   `{ "authorization_url": "https://accounts.google.com/..." }`. Mande o navegador para lá
   (`window.location = authorization_url`). Com `&redirect=1`, a mesma chamada responde `302` para o Google,
   então um link simples também funciona. `return_to` é a página do seu tema que conclui o login, por
   exemplo `https://shop.example.com/account/social`. Ela precisa estar no endereço da própria loja ou em uma
   origem listada em `CORS_ALLOW_ORIGINS`; qualquer outro valor é recusado com `400` (sem open redirect).
   Sem `return_to`, o cliente volta para o endereço da própria loja.
3. **O Google envia o cliente para o callback** (`GET /api/v1/storefront/auth/google/callback`,
   o URI de redirecionamento que o dono registrou). O core verifica `state`, PKCE e o `id_token` (assinatura
   contra as chaves do Google, emissor, audiência, expiração, `nonce` e se o Google verificou o e-mail),
   e então redireciona para `return_to`:
   - sucesso: `?login_code=<code>`. O código funciona uma vez e por um minuto.
   - falha: `?social_login_error=<code>` com `denied` (o cliente disse não no Google),
     `email_not_verified` (o Google não garante o e-mail) ou `login_failed` (qualquer outro caso,
     inclusive uma conta bloqueada). Mostre uma mensagem curta e mantenha as outras opções de login.
4. **Em `return_to`, troque o código pela sessão:** `POST /api/v1/storefront/auth/exchange` com
   `{ "login_code": "...", "binding": "<o valor guardado no sessionStorage>" }` responde como
   `/auth/code/verify` (`token`, `token_type`, `expires_in`, `user`). Um código usado ou expirado, um
   `binding` ausente ou diferente respondem todos o mesmo `400`, e o código é consumido: comece
   de novo. Remova `login_code` da barra de endereço (`history.replaceState`) logo depois de lê-lo,
   e apague o `binding` do `sessionStorage` depois da troca.

O token de sessão nunca viaja em uma URL. Se o callback for aberto com um `state` desconhecido ou já usado,
ele responde `400` e não redireciona. As três rotas têm limite por IP.

Uma conta Google cujo e-mail o Google verificou é vinculada ao cliente existente com esse
e-mail; um e-mail novo cria um cliente (sem senha). Quando esse cliente tinha se cadastrado com uma
senha e o e-mail nunca foi comprovado (sem login por código, redefinição de senha ou login com Google
antes), a senha é removida e todas as sessões terminam no momento da vinculação: o cliente
entra com o código por e-mail ou com o Google, ou define uma nova senha em "Esqueci minha senha". Veja
`SECURITY.md`.

### Pagamento, frete, checkout e pedidos {#payment-shipping-checkout-orders}
- `GET /api/v1/storefront/payment-methods`
  - Lista os métodos de pagamento ativos (o `pix-mock` nativo + plugins Wasm `payment` ativos). `card_form: true` significa que o plugin recebe o cartão no checkout: quando o cliente escolher `credit_card`, mostre os campos do cartão e envie-os como `card`.
- `POST /api/v1/storefront/shipping/rates`
  - Corpo: `{ "dest_zip": "94107", "items": [{ "sku": "...", "quantity": 1, "weight_grams": 300 }] }` (um `origin_zip` opcional só é usado como alternativa se `shipping_origin_zip` não estiver configurado em Admin → Config).
  - Envie para cotação os itens do carrinho com `requires_shipping: true`. O servidor exclui SKUs que agora pertencem a produtos afiliados. Se nenhum item sobrar, retorna uma lista vazia. Se um item virou afiliado depois de entrar no carrinho, o cliente pode removê-lo antes de finalizar a compra.
### Conta do cliente *(exige JWT do cliente)* {#customer-account-requires-customer-jwt}

- `PATCH /api/v1/storefront/account/profile` — `{ "name" }` mais `document` e `phone` opcionais (string vazia limpa o campo)
- `POST /api/v1/storefront/account/password` — `{ "current_password", "new_password" }` (mínimo de 8 caracteres)
  - Invalida todos os tokens emitidos antes e retorna um novo `{ "token", "user", ... }`. Guarde o novo token.
- `GET` / `POST /api/v1/storefront/account/addresses`
- `PUT` / `DELETE /api/v1/storefront/account/addresses/{id}`
- `POST /api/v1/storefront/account/addresses/{id}/default`
  - Corpo do `POST` e do `PUT`: `{ "recipient_name", "zip", "street", "city", "state" }` mais `label`, `phone`, `number`, `complement`, `neighborhood`, `is_default` opcionais.
  - Até 20 endereços por cliente. O primeiro vira o padrão; excluir o padrão promove o mais recente que restar.
  - Os pedidos guardam a própria cópia em `shipping_address`, então editar o catálogo de endereços nunca altera pedidos antigos.

- `GET /api/v1/storefront/address/{zip}`
  - Consulta de CEP respondida pelo plugin `address` ativo. Retorna `{ "zip", "street", "complement", "neighborhood", "city", "state" }`.
  - `404` quando não encontra ou quando nenhum plugin `address` está ativo; `400` para caracteres inválidos ou uma consulta que falhou. Mantenha todos os campos editáveis e recorra à digitação manual.
- `POST /api/v1/storefront/checkout`
  - Corpo:
    ```json
    {
      "cart_id": "<uuid>",
      "payment_plugin_id": "pix-mock",
      "customer_email": "customer@example.com",
      "shipping_service_code": "PAC",
      "shipping_address": {
        "street": "Main St",
        "number": "1000",
        "city": "San Francisco",
        "state": "CA",
        "zip": "94107"
      }
    }
    ```
  - `card` *(só quando o método tem `card_form: true` e `payment_method` é `credit_card`; obrigatório nesse caso, recusado nos demais)*: `{ "holder_name", "number", "expiry_month", "expiry_year", "cvv" }`. O core o valida, entrega ao plugin para criar a cobrança e o descarta: ele nunca é armazenado nem registrado em log. Envie-o somente por HTTPS e nunca o guarde no navegador. Se o cartão for recusado, o pedido ainda é criado, aguardando pagamento, e `payment_payload.notice` diz o motivo: deixe o cliente tentar outro cartão com `POST /orders/{id}/pay`.
  - Todos os preços, descontos e fretes são calculados no servidor. Qualquer `discount_cents` ou `shipping_cents` enviado pelo cliente é ignorado: os descontos vêm exclusivamente de cupons avaliados no servidor (`coupon_code` ou o cupom vinculado ao carrinho), e o frete é recalculado pelos plugins de frete ativos usando `store_settings.shipping_origin_zip`, o CEP de destino e o peso dos itens do carrinho (`shipping_service_code` é obrigatório quando há plugins de frete ativos, opcional/0 quando não há nenhum, e códigos desconhecidos retornam `400`). Opcionalmente, passe `shipping_plugin_slug` para desambiguar códigos de serviço idênticos entre vários plugins.
  - Executa uma transação ACID travando SKUs e cupons com `SELECT ... FOR UPDATE`, reserva o estoque por 30 minutos e retorna `payment_payload`.
- **Pedidos sem conta:** um pedido feito sem login passa para a conta do cliente quando o e-mail é provado (`POST /api/v1/storefront/auth/password/forgot` cria a conta de quem só comprou como visitante; código por e-mail e Google também valem). Só cadastrar uma senha não move os pedidos.
- `GET /api/v1/storefront/orders` e `GET /api/v1/storefront/orders/{id}` *(exige JWT do cliente)*
  - Retorna o(s) próprio(s) pedido(s) do cliente, incluindo `license_keys` (`[{ id, product_id, product_title, order_item_id, key, assigned_at, revoked }]`) para itens digitais pagos que emitem chaves de licença. As chaves são revogadas quando o pedido é cancelado ou reembolsado por completo.
- `POST /api/v1/storefront/orders/{id}/pay` *(JWT do cliente)*
  - Cria a cobrança de um pedido `pending_payment` que não tem nenhuma (o gateway falhou no checkout). Uma cobrança existente é devolvida sem alteração.
  - O corpo é opcional. Para um plugin com `card_form`, envie `{ "card": { ... } }` como no checkout; um cartão recusado deixa o pedido sem cobrança e o motivo em `payment_payload.notice`.
  - O primeiro pedido de uma assinatura ainda não tem método de pagamento: envie também `payment_method`, `customer_name` e `customer_document` quando o plugin pedir. Encontre esses pedidos por `open_order_id` em `GET /subscriptions`.
  - Para uma assinatura paga com cartão, `"save_card": true` cobra as renovações nele. Envie somente depois de avisar o cliente, com um jeito de recusar. `auto_charge` na assinatura indica que há um cartão salvo.
  - Para deixar o cliente pagar depois, mostre `payment_payload` enquanto `reservation_expires_at` estiver no futuro. Pedidos expirados viram `canceled`: ofereça adicionar os itens ao carrinho de novo.
- `POST /api/v1/storefront/orders/{id}/cancel` *(JWT do cliente)* — enquanto `pending_payment` (libera o estoque reservado) ou `paid` (as unidades voltam ao estoque e o pagamento é reembolsado pelo plugin dele). A partir de `processing` é recusado: deixe o cliente pedir à loja com uma mensagem no pedido.
- `GET` / `POST /api/v1/storefront/orders/{id}/messages` *(JWT do cliente)*
  - Corpo: `{ "body" }` (até 2000 caracteres). O `GET` marca as respostas da loja como lidas; `unread_from_staff` no pedido conta as não lidas.
  - A loja responde em **Admin → Pedidos**.
- `POST /api/v1/webhooks/plugins/{slug}`
  - Para testes locais com `pix-mock`, envie `{ "external_id": "<order.payment_external_id>", "event": "payment.paid" }`.

---

### CPF/CNPJ e nota fiscal {#cpf-cnpj-and-invoices}

- Quando um meio de pagamento tem `requires_document: true`, colete `customer_name` e `customer_document` no checkout. É verdadeiro quando o gateway precisa deles ou quando a configuração da loja `require_customer_document` (também em `GET /settings`) está ligada. O servidor confere os dígitos.
- `GET /orders` e `GET /orders/{id}` devolvem `invoice`: `null`, ou `{ status, number, series, access_key, danfe_url, xml_url, updated_at }` com `status` `authorized` ou `canceled`. Mostre os links de uma nota autorizada na página do pedido.

## Mecanismos de busca e de resposta por IA {#search-engines-and-ai-answer-engines}

Um tema servido pela OxidStore continua sendo um build estático. A cada requisição de página, o core escreve no
`index.html` dele:

| Página | Escrito pelo core |
| :--- | :--- |
| `/` | Título, descrição, Open Graph, dados `Organization`, lista de coleções e produtos |
| `/p/{slug}` | Título e descrição (`seo_title`, `seo_description`), dados `Product` com preço e estoque, texto do produto |
| `/c/{slug}` | Título, descrição, dados `CollectionPage`, lista de produtos |
| `/cart`, `/checkout`, `/account`, `/orders/...` | `noindex` |
| Qualquer outro caminho | Link canonical e descrição da loja; o seu título é mantido |

Um produto ou coleção desconhecido responde `404`.

Regras para autores de temas:

- **Use `/p/{slug}` e `/c/{slug}`** para produtos e coleções.
- **Mantenha o elemento de montagem vazio**, `<div id="app"></div>` ou `<div id="root"></div>`. O core coloca
  o texto da página ali e o seu framework o substitui quando inicia. Sem um elemento de montagem vazio,
  o texto vai para o `<noscript>`.
- As suas próprias tags Open Graph, Twitter, robots e canonical são substituídas. Título e descrição são
  substituídos apenas quando o core tem os próprios.

O core também serve `/robots.txt`, `/sitemap.xml`, `/llms.txt` e `/feeds/products.xml` (RSS 2.0
no formato Google Merchant, um item por variante; somente enquanto **Plugins → Google Merchant Center** estiver
ativo). Um arquivo do tema com um desses nomes não é
servido. Os endereços usam `APP_HOST`.

**Frontends hospedados externamente** cuidam do próprio SEO com a API pública.

---

## Suas próprias páginas (`theme.json`) {#your-own-pages-theme-json}

Um tema pode ter qualquer página que quiser, sem o Admin. Declare as que devem ser encontradas por
mecanismos de busca e de IA:

```json
{
  "slug": "my-theme",
  "name": "My Theme",
  "version": "1.0.0",
  "pages": [
    {
      "path": "/our-story",
      "title": "Our story",
      "description": "Who we are.",
      "content": "First paragraph.\n\n## A heading\n\n- A list item"
    }
  ]
}
```

- Para cada caminho declarado, o core escreve o título, a descrição e o texto na página servida, e
  o lista no `sitemap.xml`.
- `content` é texto puro: linhas em branco separam parágrafos, `## ` inicia um título, `- ` um item de lista.
- `path` usa letras minúsculas, números e `-`, com até 3 segmentos. `/p`, `/c`, `/cart`,
  `/checkout`, `/account`, `/orders`, `/privacy`, `/terms`, `/admin`, `/api`, `/media` e
  `/assets` são reservados. Até 50 páginas.
- O seu tema desenha a página. O core ignora os outros campos, então você pode adicionar os seus. A
  storefront incluída lê `layout` (`text`, `story`, `faq`, `contact`) e `menu`, então uma nova página
  nela só precisa de uma nova entrada no `theme.json`.

---

## E-mails (`emails/`) {#e-mails-emails}

Os e-mails da loja podem vir com o tema. Um arquivo `emails/<key>.html` substitui o visual da
mensagem com essa chave; sem o arquivo, o texto editado no Admin (ou o texto embutido) é
enviado com o layout próprio do core. As chaves são as que a página **E-mails** do Admin lista, por
exemplo `order.paid`, `order.shipped`, `downloads` e `password_reset`.

- `emails/_layout.html` envolve os outros arquivos: o arquivo vai onde está `{content}`.
- As variáveis dependem da mensagem (`{order}`, `{total}`, `{plan}`, `{code}`, `{link}`, `{downloads}`).
- As mensagens de pedido (`order.*`) também têm `{items}` (os produtos: uma tabela com imagem, nome,
  quantidade e preço; uma linha por produto na parte em texto puro), `{totals}` (subtotal, frete,
  desconto quando há, total), `{address}` (endereço de entrega; vazio em pedidos digitais),
  `{payment_method}` (vazio quando desconhecido) e `{order_link}` (a página do pedido do cliente,
  `/orders/<id>`; use `{order_link_attr}` em `href`). `{totals}`, `{address}` e
  `{payment_method}` trazem os próprios rótulos, então uma variável vazia não deixa nada para trás. O link é
  montado a partir de `APP_HOST`.
  `{store}`, `{color}`, `{logo}`, `{logo_url}`, `{subject}` e `{extra}` funcionam em qualquer lugar. `{extra}`
  contém o código de rastreio ou os links de download; se um arquivo não o posiciona, o core o adiciona no
  final para que nunca se perca.
  Além de recebido, pago, enviado, entregue e cancelado, os clientes recebem `order.processing`,
  `order.invoice` (número, chave e links da nota chegam em `{extra}`), `order.returned` e `order.refunded` (variáveis `{order}`, `{total}`, `{refund}`, `{order_link}`).
- Dentro de um atributo como `href`, use a forma `_attr` (`{link_attr}`): o valor é apenas escapado, não transformado em link.
- O core só substitui variáveis, e os valores são escapados. Nenhum código de um template é executado.
- Escreva para clientes de e-mail: CSS inline e tabelas, sem folhas de estilo e sem `flex`.
- O assunto e a parte em texto puro vêm do Admin ou do texto embutido. A pasta é lida
  pelo core e nunca é servida aos visitantes. A storefront de exemplo guarda um layout e um exemplo em `storefront/email-examples/`; copie-os para
  `public/emails/` do seu tema para usá-los.

## Privacidade (LGPD e GDPR) {#privacy-lgpd-and-gdpr}

Um tema deve:

1. **Perguntar antes de rastrear.** `GET /api/v1/storefront/settings` retorna `show_cookie_notice` e
   `tracking_scripts` (`{ "category": "analytics" | "marketing", "src", "attributes" }`). Carregue um script
   somente depois que o visitante aceitar a categoria dele. Ofereça aceitar, recusar e preferências com o mesmo
   destaque, e um jeito de mudar a escolha depois. Nunca coloque tags de rastreamento no `index.html`.
2. **Registrar a escolha.** `POST /api/v1/storefront/privacy/consent` com
   `{ "visitor_id": "<random uuid>", "analytics": bool, "marketing": bool }`. Envie o token do cliente
   quando houver. Pergunte de novo quando o `updated_at` da página de privacidade mudar.
3. **Mostrar as páginas legais** em `/privacy` e `/terms`: `GET /api/v1/storefront/pages/{privacy|terms}`
   responde `{ "title", "content", "updated_at" }`, ou `404` enquanto não publicada. `content` é texto puro:
   linhas em branco separam blocos, `## ` inicia um título, linhas com `- ` formam uma lista. Não renderize como HTML.
4. **Entregar aos clientes os dados deles** *(JWT do cliente)*: `GET /api/v1/storefront/account/export` e
   `POST /api/v1/storefront/account/delete` com `{ "password" }`. A exclusão é recusada enquanto um pedido
   não estiver entregue ou cancelado.

5. **Oferecer o aceite de marketing**, desmarcado por padrão. Ele é separado da escolha de cookies.
   Envie `marketing_opt_in: true` em `POST /api/v1/storefront/auth/register`,
   `POST /api/v1/storefront/auth/code/verify` ou `POST /api/v1/storefront/checkout` quando a caixa estiver
   marcada (deixar de enviar nunca retira o aceite). Na página da conta, *(JWT do cliente)*
   `GET /api/v1/storefront/account/marketing` responde `{ "opted_in", "origin", "changed_at" }` e `PUT`
   com `{ "opted_in": bool }` liga ou desliga.

`src/lib/privacy.ts` e as páginas de conta e checkout da storefront incluída implementam tudo isso.

---

## Parcelamento no cartão {#card-installments}

O dono da loja define as regras de parcelamento no Admin. Um tema mostra as opções e envia o número que o
cliente escolheu. O servidor calcula todos os valores.

### Endpoints {#endpoints}

| Método e caminho | Uso |
| :--- | :--- |
| `GET /api/v1/storefront/installments?total_cents=` | Público. Opções para um valor em centavos (total do pedido com frete, antes de qualquer taxa). |
| `GET /api/v1/storefront/orders/{id}/installments` | Token do cliente. Opções para um pedido que ainda aguarda pagamento (use antes de `POST /orders/{id}/pay`). |
| `GET /api/v1/storefront/payment-methods` | Cada método traz `supports_installments`. |
| `POST /api/v1/storefront/checkout` e `POST /api/v1/storefront/orders/{id}/pay` | Aceitam `installments` (um número). |

O valor enviado para `GET /installments` só serve para mostrar opções. No checkout, o servidor
recalcula a partir do pedido real.

Resposta: um array, sempre começando em 1x.

```json
[
  { "installments": 1, "fee_percent": 0.0, "fee_cents": 0, "total_cents": 12000,
    "installment_cents": 12000, "last_installment_cents": 12000, "interest_free": true },
  { "installments": 12, "fee_percent": 10.0, "fee_cents": 1200, "total_cents": 13200,
    "installment_cents": 1100, "last_installment_cents": 1100, "interest_free": false }
]
```

`installment_cents` é cada parcela, exceto a última; `last_installment_cents` absorve a diferença de
arredondamento. `total_cents` é o total do pedido mais `fee_cents`. Todos os valores são centavos inteiros.

### Regras para um tema {#rules-for-a-theme}

- Mostre o seletor apenas quando o método escolhido for um cartão (`credit_card`), esse método tiver
  `supports_installments: true` e a lista tiver mais de uma opção.
- Envie apenas o número: `"installments": 6`. Nunca envie valores nem taxas.
- Mostre cada opção com o valor da parcela (`6x de $20.00`) e, quando `interest_free` for
  false, o total (`total_cents`).
- O servidor recusa um número que não esteja na lista (400). Recarregue as opções quando o carrinho,
  o frete ou o cupom mudar, e volte a escolha para 1x quando ela deixar de ser oferecida.
- O 1x nunca tem taxa. Os outros métodos de pagamento sempre cobram à vista.
- O JSON do pedido tem `installments` e `installment_fee_cents`. A taxa já está dentro de
  `total_cents`. Quando `installment_fee_cents > 0`, mostre uma linha "Juros do parcelamento" no resumo
  do pedido (checkout e página do pedido).

### Sem opções, ou sem suporte do plugin {#no-options-or-no-plugin-support}

Quando a lista tem só 1x, ou o método não tem `supports_installments`, esconda o seletor e cobre
à vista (omita `installments` ou envie `1`). O core também recusa `installments` acima de 1 quando
o plugin que cobra não declara suporte (400), e nesse caso retorna só 1x no endpoint.

---

## Avaliações de produtos {#product-reviews}

Desligado até o dono da loja ativar `reviews_enabled` (em `GET /api/v1/storefront/settings`). Quando está desligado, a listagem responde `404` e `avg_rating` é `null`, então um tema não mostra nada.

| Método e caminho | Uso |
| :--- | :--- |
| `GET /api/v1/storefront/products/{slug}/reviews?page=&per_page=` | Público. `{ summary: { average, count, histogram: {"1".."5"} }, items: [{ id, rating, title, body, author, images: [url], owner_reply, created_at }], page, per_page, total }`. Somente avaliações aprovadas, das mais novas para as mais antigas. `author` é "Maria L.". |
| `GET /api/v1/storefront/products/{slug}/reviews/eligibility` | Token do cliente. `{ enabled, eligible, reason, review }`. `reason`: `ok`, `not_purchased`, `already_reviewed` (então `review` é a do próprio cliente, com o `status` dela), `disabled`. |
| `POST /api/v1/storefront/products/{slug}/reviews` | Token do cliente. `{ "rating": 1-5, "title": "optional, max 120", "body": "10-2000 characters, plain text" }`. `403` sem compra, `409` se já avaliou, `429` quando limitado. Começa como `pending`. |
| `PATCH /api/v1/storefront/reviews/{id}` | Token do cliente, avaliação própria. Qualquer um entre `rating`, `title`, `body`. Volta para `pending`. |
| `DELETE /api/v1/storefront/reviews/{id}` | Token do cliente, avaliação própria. |
| `POST /api/v1/storefront/reviews/{id}/images` | Token do cliente, campo multipart `file` (JPEG, PNG, WebP ou GIF, até 5 MB, 3 por avaliação). Retorna a avaliação; ela volta para `pending`. |
| `DELETE /api/v1/storefront/reviews/{id}/images/{image_id}` | Token do cliente, avaliação própria. |

- Crie a avaliação primeiro e depois envie as fotos para o `id` retornado. Avise o cliente de que ela aparece depois que a loja aprovar, e mostre a avaliação pendente do próprio cliente a partir de `eligibility`.
- As listagens e os detalhes de produto trazem `avg_rating` (duas casas decimais, `null` sem avaliações aprovadas) e `review_count`, sem requisição extra por produto.
- Imprima o texto das avaliações como texto, nunca como HTML. Abra as fotos com `loading="lazy"` e um `alt`.
- **Mecanismos de busca:** quando `review_count > 0`, adicione `aggregateRating` ao JSON-LD do produto: `{ "@type": "AggregateRating", "ratingValue": avg_rating, "reviewCount": review_count }`. Você também pode adicionar cada avaliação como `Review` com `author`, `reviewRating.ratingValue` e `reviewBody`. Descreva apenas o que está visível na página, e somente avaliações aprovadas.
- Mostre o formulário de escrita apenas quando `eligibility.eligible` for true; o servidor verifica de novo a cada escrita.

---

## Pedidos depois da venda (rastreio e devoluções) {#orders-after-the-sale-tracking-and-returns}

Todas as rotas exigem o token do cliente e só alcançam os pedidos do próprio cliente.

| Método e caminho | Uso |
| :--- | :--- |
| `GET /api/v1/storefront/orders/{id}/after-sales` | `{ shipments, returns, refunds, refunded_cents }` |
| `POST /api/v1/storefront/orders/{id}/returns` | `{ "reason": "...", "items": [{ "order_item_id": "uuid", "quantity": 1 }] }` |
| `POST /api/v1/storefront/returns/{id}/cancel` | Cancela uma devolução que a loja ainda não respondeu. |

- Mostre `carrier`, `tracking_code`, `tracking_url` e `status` de cada envio
  (`preparing`, `shipped`, `delivered`, `failed`).
- Ofereça uma devolução somente quando o pedido estiver `delivered`. Para cada item, subtraia as quantidades das
  devoluções que não estão `rejected` nem `canceled`.
- Quando a loja recebe as devoluções de todas as unidades de um pedido, o pedido vira `returned`. Uma devolução
  parcial deixa o pedido `delivered`.
- `status` da devolução: `requested`, `approved`, `rejected`, `received`, `canceled`. Mostre `store_note`,
  `return_code` e `return_url` quando presentes.
- `status` do reembolso: `pending`, `completed`, `failed`. Os valores são centavos inteiros.
- Abra os links de rastreio e de devolução com `rel="noopener noreferrer"`.

---

## 3. Publicando e atualizando sua Storefront própria {#_3-deploying-updating-your-custom-storefront}

Você tem **duas formas** de publicar e atualizar uma storefront própria em uma instância da OxidStore que já está rodando — sem mexer no banco de dados, nos pedidos, nos plugins ou no `/admin`:

### Opção A — Enviar um `.zip` direto no Admin (builds estáticos: Vue, React, Vite, Astro, Svelte) {#option-a-—-upload-a-zip-directly-in-admin-static-builds-vue-react-vite-astro-svelte}
1. Faça o build da sua storefront localmente (`npm run build` → `dist/`).
2. Adicione um `theme.json` ao lado do `index.html` (no Vite, coloque em `public/`):
   ```json
   { "slug": "my-theme", "name": "My Theme", "version": "1.0.0", "min_oxidstore_version": "0.0.3-alpha" }
   ```
   `slug`, `name` e uma `version` SemVer são obrigatórios. A mesma versão com conteúdo diferente é recusada. As últimas 5 versões anteriores de cada tema podem ser restauradas em **Admin → Vitrine**. Um tema instalado antes dessa exigência continua funcionando, mas não está no histórico.
3. Compacte a pasta `dist/` em um zip (precisa ter o `index.html` na raiz ou dentro de uma única pasta de nível superior, como `dist/index.html`).
4. Abra **Admin → Vitrine** (`/admin/storefront`) e envie o arquivo `.zip`.
5. A OxidStore o extrai em `storage/themes/` e o serve imediatamente em `/` — sem reiniciar, sem downtime, e as atualizações do core da OxidStore nunca o sobrescrevem. Você também pode clicar em **Voltar ao padrão** a qualquer momento.

### Opção B — Hospedar externamente via API headless (SSR: Next.js, Nuxt, Remix, mobile) {#option-b-—-host-externally-via-headless-api-ssr-next-js-nuxt-remix-mobile}
1. Mantenha a OxidStore rodando em `https://api.yourstore.com` (servindo `/api/v1/*` e `/admin`).
2. Publique sua storefront própria na **Vercel, Cloudflare Pages, Netlify**, ou em um contêiner Docker próprio apontando para `https://api.yourstore.com`.
3. Cada `git push` no repositório da sua storefront atualiza a sua storefront independentemente do core da OxidStore.

---

## 4. Implementação de referência {#_4-live-reference-implementation}
Veja a Storefront de referência embutida em `storefront/` (Vue 3 + TypeScript + Tailwind CSS). Ela segue o visual Oriental Brutalismo; a cor de destaque é `--color-primary` em `src/style.css`. Ela implementa os itens abaixo e é o lugar para copiar deles:

- Avaliações: `src/lib/reviews.ts`, `src/components/reviews/` (lista, formulário com fotos, elegibilidade, edição e exclusão) e `src/lib/seo.ts` (`aggregateRating`).
- Login com Google: `src/lib/social.ts` (binding, start, exchange, erros) e `GoogleButton.vue`.
- Parcelamento: a dica na página do produto (`installmentHint` em `src/lib/api.ts`) e as opções em `CheckoutView.vue`.
- Cupons (`CouponBox.vue`, links `?cupom=CODE`), preço sob consulta, assinaturas, rastreio de pedidos e devoluções, os fluxos de privacidade, busca, coleções, tags, prévia de rascunho e suas próprias páginas a partir do `theme.json`.

Duas coisas que a API pública não entrega a um tema: o carrinho não diz que tipo de cupom está aplicado (um cupom de frete grátis mostra `discount_cents: 0` até o checkout) nem quais itens ele cobre, e a listagem de produtos não tem ordenação nem filtro de preço (o catálogo incluído ordena no navegador sobre até 300 produtos).
