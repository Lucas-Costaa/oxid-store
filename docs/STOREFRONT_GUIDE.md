# OxidStore — Storefront Development Guide (Headless API)

This guide documents every rule, endpoint contract, and best practice for building a custom Storefront (Vue, React, Next.js, Nuxt, Astro, Mobile) powered by the **OxidStore** Headless API.

---

> **Ready-made theme:** [oxid-store-storefront-template](https://github.com/oxid-store/oxid-store-storefront-template) is a complete dark theme (Oriental Brutalismo). Upload the `.zip` from its releases in **Admin → Storefront**, or fork it as a starting point.

## 1. Golden Rules (Mandatory)

1. **Monetary values are always integer cents (`i64`):** Every `*_cents` field (`price_cents`, `compare_at_price_cents`, `subtotal_cents`, `shipping_cents`, `discount_cents`, `total_cents`) is an integer in cents. Never send floats to the API.
   - Example: `$129.90` = `12990`.
2. **Fetch store settings on boot:** Call `GET /api/v1/storefront/settings` to read `store_name`, `default_locale`, `default_currency`, `accepted_currencies`, `country_code`, `weight_unit`, and `dimension_unit`. Use `default_locale` and `default_currency` to format prices dynamically.
3. **Real available stock:** Always check `variant.available_stock` (`stock_quantity - reserved_quantity`) before enabling the Add-to-Cart button.
4. **Per-variant images:** Each variant may define `variant.image_url`. When a shopper selects a variant with a non-null `image_url`, swap the main product photo to `variant.image_url` (falling back to `product.images[0].url`).
5. **Anonymous cart by UUID:** Persist `cart.id` in `localStorage` or a cookie. When the shopper logs in or registers, call `POST /api/v1/storefront/carts/{id}/attach` with the customer JWT to attach the anonymous cart to their account.
6. **Media URLs:** Image URLs in `product.images[].url` and `variant.image_url` may be relative (`/media/...` when `local-storage` is active) or absolute (`https://cdn.example.com/...` when an S3/R2/MinIO Wasm plugin is active). Support both in your `<img src>`.

---

## 2. Public Storefront Endpoints (`/api/v1/storefront`)

### Store Settings & Health
- `GET /api/v1/storefront/status` — Returns API health/version status.
- `GET /api/v1/storefront/settings` — Returns store name, description, support email, default locale, default currency, accepted currencies, country, timezone, measurement units, and `shipping_origin_zip`.
  - `price_request_url`: where a product with `price_on_request: true` sends the shopper (`https://`, `http://`, `mailto:` or `tel:`, or `null`). It may hold the placeholders `{product}` (title), `{url}` (product page address) and `{slug}`: replace them with the URL-encoded value. A `mailto:` link with no `subject` or `body` should get them filled in with the product title and link; a `wa.me` link with no `text` should get one. Open `http(s)` links in a new tab with `rel="noopener noreferrer"`. Use the label "Ask for the price" (or "Ask on WhatsApp" for `wa.me`). Only use `http(s)`, `mailto:` and `tel:` links.
  - `whatsapp_number` (old): digits with country code. When `price_request_url` is `null`, build `https://wa.me/<number>?text=...` from it.

### Catalog, Collections & Manufacturers
- `GET /api/v1/storefront/collections`
  - Lists all collections/categories ordered by `position`.
- `GET /api/v1/storefront/manufacturers`
  - Lists all manufacturers ordered by `name` (`id`, `name`, `slug`, `logo_url`, `website`). Admin integration IDs (`external_id`) are never exposed.
- `GET /api/v1/storefront/products?search=&collection=&manufacturer=&page=1&per_page=20`
  - Returns only `active` products, hydrated with `manufacturer` (and `brand` filled with the manufacturer name), `variants` (including `gtin`, `image_url`, and `compare_at_price_cents`; `cost_cents` and `external_id` are never exposed), `images`, and `collections`.
  - Pass `manufacturer=<slug>` to filter by manufacturer.
- `GET /api/v1/storefront/products/{slug}`
  - Returns full details for an active product by `slug`.

A product with `"subscription_only": true` is not sold on its own: hide its price, stock and buy
button, and offer only its plans (`GET /subscription-plans`, matched by `variant_id`). The cart and
the checkout refuse it.

A product with `"product_type": "affiliate"` carries an `affiliate_url` and an empty `variants` list.
Keep the theme's product layout, photos and description. In the purchase area, replace the
quantity selector and cart button with a **Comprar** link to `affiliate_url` with
`rel="sponsored nofollow noopener"`. Use the product type to select this action.
Keep the URL's tracking parameters intact. The marketplace handles the purchase.

### Cart & Coupons
- `POST /api/v1/storefront/carts`
  - No body needed: the cart always uses the store currency. Accepts optional `Authorization: Bearer <customer_jwt>`.
- `GET /api/v1/storefront/carts/{id}`
  - Returns `items`, `items_count`, `subtotal_cents`, `discount_code`, `discount_cents`, `discount_first_order_only`, `discount_max_uses_per_customer`, and `total_cents`.
- `POST /api/v1/storefront/carts/{id}/items`
  - Body: `{ "variant_id": "<uuid>", "quantity": 1 }`. Validates active product and `available_stock`.
- `PATCH /api/v1/storefront/carts/{id}/items/{item_id}`
  - Body: `{ "quantity": 2 }` (`quantity <= 0` removes the item).
- `DELETE /api/v1/storefront/carts/{id}/items/{item_id}`
- `POST /api/v1/storefront/carts/{id}/coupon`
  - Body: `{ "code": "WELCOME10" }`. Validates eligibility, date window, usage limit, and minimum order value.
  - A coupon can be for a first purchase only (`discount_first_order_only`) or limited per customer (`discount_max_uses_per_customer`). This public endpoint never looks up an e-mail, so it does not tell whether an address has bought: for a guest it accepts the coupon and the cart carries those two fields, so the theme can warn that it is checked at checkout. With a customer token the customer's own history is checked here. Checkout is the final check and answers `400` with `this coupon is only for a first purchase`, `you already used this coupon` or `enter your e-mail to use this coupon`; themes can match these texts to show their own.
- `DELETE /api/v1/storefront/carts/{id}/coupon`
- `POST /api/v1/storefront/carts/{id}/attach` *(Requires Customer JWT)*

### Customer Authentication
- `POST /api/v1/storefront/auth/register` — `{ "name", "email", "password" }` (minimum 8 characters) plus optional `document` (generic tax ID, normalized without country-specific rules) and `phone`
- `POST /api/v1/storefront/auth/login` — `{ "email", "password" }`
- `GET /api/v1/storefront/auth/me` *(Requires `Authorization: Bearer <token>`)*
- `POST /api/v1/storefront/auth/password/forgot` — `{ "email" }`. Always answers `{ "ok": true }`.
- `POST /api/v1/storefront/auth/password/reset` — `{ "token", "password" }`. The link works once, for 1 hour, and ends every session of that user.

**Every theme must serve `/account/reset-password?token=...`**: that is the link customers receive
by e-mail. A customer token is never accepted by the Admin API, even for an admin user.

### Social login (Sign in with Google)

The owner turns it on in the Admin (**Social login**). Until then nothing here is active and the
e-mail and password sign-in work as before. A theme must:

1. **Show the button only when `GET /api/v1/storefront/settings` has `"social_logins": ["google"]`.**
   The list is empty when the login is off, or has no Client ID or Client Secret. A store with an
   empty list simply has no button. The list does not depend on `customer_login_mode`.
2. **Make a `binding`, then start the sign-in.** The `binding` ties the whole sign-in to the browser
   that began it, so a link made by someone else cannot log your customer into the attacker's
   account. Generate it with a cryptographic random source (for example 32 bytes from
   `crypto.getRandomValues`, encoded as base64url: 43 characters), keep it in `sessionStorage`, and
   send it twice: at `start` and at `exchange`. It must be 32 to 128 characters of `A-Z a-z 0-9 - _`.
   Never use `Math.random`, and never put it in the URL of the page you return to.
   `GET /api/v1/storefront/auth/google/start?binding=<binding>&return_to=<url>` answers
   `{ "authorization_url": "https://accounts.google.com/..." }`. Send the browser there
   (`window.location = authorization_url`). With `&redirect=1` the same call answers `302` to Google,
   so a plain link also works. `return_to` is the page of your theme that finishes the sign-in, for
   example `https://shop.example.com/account/social`. It must be on the store's own address or on an
   origin listed in `CORS_ALLOW_ORIGINS`; any other value is refused with `400` (no open redirect).
   Without `return_to`, the customer returns to the store's own address.
3. **Google sends the customer to the callback** (`GET /api/v1/storefront/auth/google/callback`,
   the redirect URI the owner registered). The core checks `state`, PKCE and the `id_token` (signature
   against Google's keys, issuer, audience, expiry, `nonce`, and that Google verified the e-mail),
   then redirects to `return_to`:
   - success: `?login_code=<code>`. The code works once and for one minute.
   - failure: `?social_login_error=<code>` with `denied` (the customer said no at Google),
     `email_not_verified` (Google does not vouch for the e-mail) or `login_failed` (anything else,
     including a blocked account). Show a short message and keep the other sign-in options.
4. **On `return_to`, trade the code for the session:** `POST /api/v1/storefront/auth/exchange` with
   `{ "login_code": "...", "binding": "<the value kept in sessionStorage>" }` answers like
   `/auth/code/verify` (`token`, `token_type`, `expires_in`, `user`). A used or expired code, a
   missing `binding` or a different one all answer the same `400`, and the code is consumed: start
   again. Remove `login_code` from the address bar (`history.replaceState`) right after reading it,
   and delete the `binding` from `sessionStorage` after the exchange.

The session token never travels in a URL. If the callback is opened with an unknown or used `state`,
it answers `400` and does not redirect. All three routes are limited per IP.

A Google account whose e-mail Google has verified is linked to the existing customer with that
e-mail; a new e-mail creates a customer (no password). When that customer had registered with a
password and the e-mail was never proven (no code sign-in, password reset or Google sign-in
before), the password is removed and every session ends at the moment of linking: the customer
signs in with the e-mail code or Google, or sets a new password with "forgot password". See
`SECURITY.md`.

### Payment, Shipping, Checkout & Orders
- `GET /api/v1/storefront/payment-methods`
  - Lists active payment methods (native `pix-mock` + active `payment` Wasm plugins). `card_form: true` means the plugin takes the card in the checkout: when the customer picks `credit_card`, show card fields and send them as `card`.
- `POST /api/v1/storefront/shipping/rates`
  - Body: `{ "dest_zip": "94107", "items": [{ "sku": "...", "quantity": 1, "weight_grams": 300 }] }` (an optional `origin_zip` is only used as fallback if `shipping_origin_zip` is not configured in Admin → Settings).
  - Quote cart items with `requires_shipping: true`. The server excludes any SKU that now belongs to an affiliate product. A request with no remaining items returns an empty list. If an item became an affiliate after it was added to the cart, the customer can remove it before checking out.
### Customer account *(Requires Customer JWT)*

- `PATCH /api/v1/storefront/account/profile` — `{ "name" }` plus optional `document` and `phone` (empty string clears the field)
- `POST /api/v1/storefront/account/password` — `{ "current_password", "new_password" }` (minimum 8 characters)
  - Invalidates every token issued before and returns a new `{ "token", "user", ... }`. Store the new token.
- `GET` / `POST /api/v1/storefront/account/addresses`
- `PUT` / `DELETE /api/v1/storefront/account/addresses/{id}`
- `POST /api/v1/storefront/account/addresses/{id}/default`
  - Body for `POST` and `PUT`: `{ "recipient_name", "zip", "street", "city", "state" }` plus optional `label`, `phone`, `number`, `complement`, `neighborhood`, `is_default`.
  - Up to 20 addresses per customer. The first one becomes the default; deleting the default promotes the most recent remaining one.
  - Orders keep their own copy in `shipping_address`, so editing the address book never changes past orders.

- `GET /api/v1/storefront/address/{zip}`
  - Postal code lookup answered by the active `address` plugin. Returns `{ "zip", "street", "complement", "neighborhood", "city", "state" }`.
  - `404` when not found or no `address` plugin is active; `400` for invalid characters or a failed lookup. Keep every field editable and fall back to manual input.
- `POST /api/v1/storefront/checkout`
  - Body:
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
  - `card` *(only when the method has `card_form: true` and `payment_method` is `credit_card`; required then, refused otherwise)*: `{ "holder_name", "number", "expiry_month", "expiry_year", "cvv" }`. The core checks it, hands it to the plugin to create the charge and drops it: it is never stored or logged. Send it only over HTTPS and never keep it in the browser. If the card is refused the order is still created, awaiting payment, and `payment_payload.notice` says why: let the customer try another card with `POST /orders/{id}/pay`.
  - All prices, discounts, and shipping rates are computed on the server. Any client-sent `discount_cents` or `shipping_cents` is ignored: discounts come exclusively from server-evaluated coupons (`coupon_code` or the coupon attached to the cart), and shipping is recalculated via active shipping plugins using `store_settings.shipping_origin_zip`, the destination ZIP, and cart item weights (`shipping_service_code` is required when shipping plugins are active, optional/0 when none are active, and unknown codes return `400`). Optionally pass `shipping_plugin_slug` to disambiguate identical service codes across multiple plugins.
  - Runs an ACID transaction locking SKUs and coupons with `SELECT ... FOR UPDATE`, reserves stock for 30 minutes, and returns `payment_payload`.
- **Guest orders:** an order placed without signing in moves to the customer account once the e-mail is proven (`POST /api/v1/storefront/auth/password/forgot` creates the account for a guest buyer; sign-in code and Google also count). Registering with a password alone does not move orders.
- `GET /api/v1/storefront/orders` and `GET /api/v1/storefront/orders/{id}` *(Requires Customer JWT)*
  - Returns the customer's own order(s), including `license_keys` (`[{ id, product_id, product_title, order_item_id, key, assigned_at, revoked }]`) for paid digital items that issue license keys. Keys are revoked when the order is canceled or refunded in full.
- `POST /api/v1/storefront/orders/{id}/pay` *(Customer JWT)*
  - Creates the charge for a `pending_payment` order that has none (the gateway failed at checkout). An existing charge is returned unchanged.
  - The body is optional. For a plugin with `card_form`, send `{ "card": { ... } }` as in the checkout; a refused card leaves the order without a charge and the reason in `payment_payload.notice`.
  - A subscription's first order has no payment method yet: also send `payment_method`, `customer_name` and `customer_document` when the plugin asks for them. Find these orders by `open_order_id` in `GET /subscriptions`.
  - For a subscription paid by card, `"save_card": true` charges the renewals to it. Send it only after telling the customer, with a way to refuse. `auto_charge` in the subscription says a card is saved.
  - To let the customer pay later, show `payment_payload` while `reservation_expires_at` is in the future. Expired orders become `canceled`: offer to add the items to the cart again.
- `POST /api/v1/storefront/orders/{id}/cancel` *(Customer JWT)* — while `pending_payment` (releases the reserved stock) or `paid` (the units go back to stock and the payment is refunded through its plugin). From `processing` on it is refused: let the customer ask the store with a message on the order.
- `GET` / `POST /api/v1/storefront/orders/{id}/messages` *(Customer JWT)*
  - Body: `{ "body" }` (up to 2000 characters). `GET` marks store replies as read; `unread_from_staff` on the order counts the unread ones.
  - The store answers in **Admin → Orders**.
- `POST /api/v1/webhooks/plugins/{slug}`
  - For local testing with `pix-mock`, send `{ "external_id": "<order.payment_external_id>", "event": "payment.paid" }`.

---

### CPF/CNPJ and invoices

- When a payment method has `requires_document: true`, collect `customer_name` and `customer_document` at checkout. It is true when the gateway needs them or the store setting `require_customer_document` (also in `GET /settings`) is on. The server checks the digits.
- `GET /orders` and `GET /orders/{id}` return `invoice`: `null`, or `{ status, number, series, access_key, danfe_url, xml_url, updated_at }` with `status` `authorized` or `canceled`. Show the links of an authorized invoice on the order page.

## Search Engines and AI Answer Engines

A theme served by OxidStore stays a static build. On every page request the core writes into its
`index.html`:

| Page | Written by the core |
| :--- | :--- |
| `/` | Title, description, Open Graph, `Organization` data, list of collections and products |
| `/p/{slug}` | Title and description (`seo_title`, `seo_description`), `Product` data with price and stock, product text |
| `/c/{slug}` | Title, description, `CollectionPage` data, list of products |
| `/cart`, `/checkout`, `/account`, `/orders/...` | `noindex` |
| Any other path | Canonical link and store description; your title is kept |

An unknown product or collection answers `404`.

Rules for theme authors:

- **Use `/p/{slug}` and `/c/{slug}`** for products and collections.
- **Keep the mount element empty**, `<div id="app"></div>` or `<div id="root"></div>`. The core puts
  the page text there and your framework replaces it when it starts. Without an empty mount element
  the text goes into `<noscript>`.
- Your own Open Graph, Twitter, robots and canonical tags are replaced. Title and description are
  replaced only when the core has its own.

The core also serves `/robots.txt`, `/sitemap.xml`, `/llms.txt` and `/feeds/products.xml` (RSS 2.0
in Google Merchant format, one item per variant; only while **Plugins → Google Merchant Center** is
on). A theme file with one of these names is not
served. Addresses use `APP_HOST`.

**Externally hosted frontends** handle their own SEO with the public API.

---

## Your Own Pages (`theme.json`)

A theme can have any page it wants, without the Admin. Declare the ones that should be found by
search and AI engines:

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

- For each declared path the core writes the title, description and text into the served page, and
  lists it in `sitemap.xml`.
- `content` is plain text: blank lines separate paragraphs, `## ` starts a heading, `- ` a list item.
- `path` uses lowercase letters, numbers and `-`, with up to 3 segments. `/p`, `/c`, `/cart`,
  `/checkout`, `/account`, `/orders`, `/privacy`, `/terms`, `/admin`, `/api`, `/media` and
  `/assets` are reserved. Up to 50 pages.
- Your theme draws the page. The core ignores other fields, so you may add your own. The bundled
  storefront reads `layout` (`text`, `story`, `faq`, `contact`) and `menu`, so a new page there
  needs only a new entry in `theme.json`.

---

## E-mails (`emails/`)

The store's e-mails can come with the theme. A file `emails/<key>.html` replaces the look of the
message with that key; without a file, the wording edited in the Admin (or the built-in wording) is
sent with the core's own layout. The keys are the ones the **E-mails** page of the Admin lists, for
example `order.paid`, `order.shipped`, `downloads` and `password_reset`.

- `emails/_layout.html` wraps the other files: the file goes where `{content}` is.
- Variables depend on the message (`{order}`, `{total}`, `{plan}`, `{code}`, `{link}`, `{downloads}`).
- The order messages (`order.*`) also have `{items}` (the products: a table with image, name,
  quantity and price; one line per product in the plain-text part), `{totals}` (subtotal, shipping,
  discount when there is one, total), `{address}` (shipping address; empty for digital orders),
  `{payment_method}` (empty when unknown) and `{order_link}` (the customer's order page,
  `/orders/<id>`; use `{order_link_attr}` in `href`). `{totals}`, `{address}` and
  `{payment_method}` carry their own labels, so an empty one leaves nothing behind. The link is
  built from `APP_HOST`.
  `{store}`, `{color}`, `{logo}`, `{logo_url}`, `{subject}` and `{extra}` work everywhere. `{extra}`
  holds the tracking code or the download links; if a file does not place it, the core adds it at the
  end so it never gets lost.
  Besides received, paid, shipped, delivered and canceled, customers get `order.processing`,
  `order.invoice` (the invoice number, key and links arrive in `{extra}`),
  `order.returned` and `order.refunded` (variables `{order}`, `{total}`, `{refund}`, `{order_link}`).
- Inside an attribute such as `href`, use the `_attr` form (`{link_attr}`): the value is only escaped, not turned into a link.
- The core only replaces variables, and the values are escaped. No code in a template runs.
- Write for mail clients: inline CSS and tables, no style sheets and no `flex`.
- The subject and the plain-text part come from the Admin or the built-in wording. The folder is read
  by the core and is never served to visitors. The sample storefront keeps a layout and an example in `storefront/email-examples/`; copy them to
  `public/emails/` of your theme to use them.

## Privacy (LGPD and GDPR)

A theme must:

1. **Ask before tracking.** `GET /api/v1/storefront/settings` returns `show_cookie_notice` and
   `tracking_scripts` (`{ "category": "analytics" | "marketing", "src", "attributes" }`). Load a script
   only after the visitor accepts its category. Offer accept, reject and preferences with the same
   weight, and a way to change the choice later. Never put tracking tags in `index.html`.
2. **Record the choice.** `POST /api/v1/storefront/privacy/consent` with
   `{ "visitor_id": "<random uuid>", "analytics": bool, "marketing": bool }`. Send the customer token
   when there is one. Ask again when the `updated_at` of the privacy page changes.
3. **Show the legal pages** at `/privacy` and `/terms`: `GET /api/v1/storefront/pages/{privacy|terms}`
   answers `{ "title", "content", "updated_at" }`, or `404` while unpublished. `content` is plain text:
   blank lines separate blocks, `## ` starts a heading, `- ` lines form a list. Do not render it as HTML.
4. **Give customers their data** *(Customer JWT)*: `GET /api/v1/storefront/account/export`, and
   `POST /api/v1/storefront/account/delete` with `{ "password" }`. Deletion is refused while an order
   is not delivered or canceled.

5. **Offer the marketing opt-in**, unticked by default. It is separate from the cookie choice.
   Send `marketing_opt_in: true` with `POST /api/v1/storefront/auth/register`,
   `POST /api/v1/storefront/auth/code/verify` or `POST /api/v1/storefront/checkout` when the box is
   ticked (leaving it out never withdraws). On the account page, *(Customer JWT)*
   `GET /api/v1/storefront/account/marketing` answers `{ "opted_in", "origin", "changed_at" }` and
   `PUT` with `{ "opted_in": bool }` turns it on or off.

`src/lib/privacy.ts` and the account and checkout pages of the bundled storefront implement all of this.

---

## Card Installments

The owner sets installment rules in the Admin. A theme shows the options and sends the number the
customer picked. The server works out every amount.

### Endpoints

| Method and path | Use |
| :--- | :--- |
| `GET /api/v1/storefront/installments?total_cents=` | Public. Options for an amount in cents (order total with shipping, before any fee). |
| `GET /api/v1/storefront/orders/{id}/installments` | Customer token. Options for an order that still awaits payment (use it before `POST /orders/{id}/pay`). |
| `GET /api/v1/storefront/payment-methods` | Each method carries `supports_installments`. |
| `POST /api/v1/storefront/checkout` and `POST /api/v1/storefront/orders/{id}/pay` | Accept `installments` (a number). |

The amount sent to `GET /installments` only serves to show options. At checkout the server
recalculates from the real order.

Response: an array, always starting with 1x.

```json
[
  { "installments": 1, "fee_percent": 0.0, "fee_cents": 0, "total_cents": 12000,
    "installment_cents": 12000, "last_installment_cents": 12000, "interest_free": true },
  { "installments": 12, "fee_percent": 10.0, "fee_cents": 1200, "total_cents": 13200,
    "installment_cents": 1100, "last_installment_cents": 1100, "interest_free": false }
]
```

`installment_cents` is each installment but the last; `last_installment_cents` takes the rounding
difference. `total_cents` is the order total plus `fee_cents`. All amounts are integer cents.

### Rules for a theme

- Show the picker only when the chosen method is a card (`credit_card`), that method has
  `supports_installments: true` and the list has more than one option.
- Send only the number: `"installments": 6`. Never send amounts or fees.
- Show each option with the installment value (`6x of $20.00`) and, when `interest_free` is
  false, the total (`total_cents`).
- The server refuses a number that is not in the list (400). Reload the options when the cart,
  the shipping or the coupon changes, and reset the choice to 1x when it is no longer offered.
- 1x never has a fee. Other payment methods always charge in one payment.
- The order JSON has `installments` and `installment_fee_cents`. The fee is already inside
  `total_cents`. When `installment_fee_cents > 0`, show an "Installment fee" line in the order
  summary (checkout and order page).

### No options, or no plugin support

When the list has only 1x, or the method has no `supports_installments`, hide the picker and charge
in one payment (omit `installments` or send `1`). The core also refuses `installments` above 1 when
the plugin that charges does not declare support (400), and returns only 1x from the endpoint in
that case.

---

## Product Reviews

Off until the owner turns on `reviews_enabled` (in `GET /api/v1/storefront/settings`). When it is off, the list answers `404` and `avg_rating` is `null`, so a theme shows nothing.

| Method and path | Use |
| :--- | :--- |
| `GET /api/v1/storefront/products/{slug}/reviews?page=&per_page=` | Public. `{ summary: { average, count, histogram: {"1".."5"} }, items: [{ id, rating, title, body, author, images: [url], owner_reply, created_at }], page, per_page, total }`. Approved reviews only, newest first. `author` is "Maria L.". |
| `GET /api/v1/storefront/products/{slug}/reviews/eligibility` | Customer token. `{ enabled, eligible, reason, review }`. `reason`: `ok`, `not_purchased`, `already_reviewed` (then `review` is the customer's own, with its `status`), `disabled`. |
| `POST /api/v1/storefront/products/{slug}/reviews` | Customer token. `{ "rating": 1-5, "title": "optional, max 120", "body": "10-2000 characters, plain text" }`. `403` until a physical product is delivered (a digital one only has to be paid), `409` if already reviewed, `429` when limited. It starts as `pending`. |
| `PATCH /api/v1/storefront/reviews/{id}` | Customer token, own review. Any of `rating`, `title`, `body`. Goes back to `pending`. |
| `DELETE /api/v1/storefront/reviews/{id}` | Customer token, own review. |
| `POST /api/v1/storefront/reviews/{id}/images` | Customer token, multipart field `file` (JPEG, PNG, WebP or GIF, up to 5 MB, 3 per review). Returns the review; it goes back to `pending`. |
| `DELETE /api/v1/storefront/reviews/{id}/images/{image_id}` | Customer token, own review. |

- Create the review first, then upload the photos to the returned `id`. Tell the customer it appears after the store approves it, and show a customer's own pending review from `eligibility`.
- Product lists and details carry `avg_rating` (two decimals, `null` without approved reviews) and `review_count`, with no extra request per product.
- Print review text as text, never as HTML. Open photos with `loading="lazy"` and an `alt`.
- **Search engines:** when `review_count > 0`, add `aggregateRating` to the product's JSON-LD: `{ "@type": "AggregateRating", "ratingValue": avg_rating, "reviewCount": review_count }`. You can also add each review as `Review` with `author`, `reviewRating.ratingValue` and `reviewBody`. Only describe what is visible on the page, and only approved reviews.
- Show the write form only when `eligibility.eligible` is true; the server checks again on every write.

---

## Orders After the Sale (Tracking and Returns)

All routes need the customer token and only reach the customer's own orders.

| Method and path | Use |
| :--- | :--- |
| `GET /api/v1/storefront/orders/{id}/after-sales` | `{ shipments, returns, refunds, refunded_cents }` |
| `POST /api/v1/storefront/orders/{id}/returns` | `{ "reason": "...", "items": [{ "order_item_id": "uuid", "quantity": 1 }] }` |
| `POST /api/v1/storefront/returns/{id}/cancel` | Cancels a return the store has not answered. |

- Show each shipment's `carrier`, `tracking_code`, `tracking_url` and `status`
  (`preparing`, `shipped`, `delivered`, `failed`).
- Offer a return only when the order is `delivered`. For each item, subtract the quantities of
  returns that are not `rejected` or `canceled`.
- When the store receives the returns of every unit of an order, the order becomes `returned`. A partial
  return leaves the order `delivered`.
- Return `status`: `requested`, `approved`, `rejected`, `received`, `canceled`. Show `store_note`,
  `return_code` and `return_url` when present.
- Refund `status`: `pending`, `completed`, `failed`. Amounts are integer cents.
- Open tracking and return links with `rel="noopener noreferrer"`.

---

## 3. Deploying & Updating Your Custom Storefront

You have **two ways** to deploy and update a custom storefront on an already-running OxidStore instance — without touching your database, orders, plugins, or `/admin`:

### Option A — Upload a `.zip` directly in Admin (Static Builds: Vue, React, Vite, Astro, Svelte)
1. Build your storefront locally (`npm run build` → `dist/`).
2. Add a `theme.json` next to `index.html` (in Vite, put it in `public/`):
   ```json
   { "slug": "my-theme", "name": "My Theme", "version": "1.0.0", "min_oxidstore_version": "0.0.3-alpha" }
   ```
   `slug`, `name` and a SemVer `version` are required. The same version with different content is refused. The last 5 previous versions of each theme can be restored in **Admin → Storefront**. A theme installed before this requirement keeps working, but is not in the history.
3. Zip the `dist/` folder (must include `index.html` at root or inside a single top-level folder like `dist/index.html`).
4. Open **Admin → Storefront** (`/admin/storefront`) and upload the `.zip` archive.
5. OxidStore extracts it into `storage/themes/` and serves it live at `/` immediately — zero restart, zero downtime, and OxidStore Core updates never overwrite it. You can also click **Reset to Default** at any time.

### Option B — Host Externally via Headless API (SSR: Next.js, Nuxt, Remix, Mobile)
1. Keep OxidStore running at `https://api.yourstore.com` (serving `/api/v1/*` and `/admin`).
2. Deploy your custom storefront to **Vercel, Cloudflare Pages, Netlify**, or its own Docker container pointing to `https://api.yourstore.com`.
3. Every `git push` to your storefront repo updates your storefront independently of OxidStore Core.

---

## 4. Live Reference Implementation
See the built-in reference Storefront in `storefront/` (Vue 3 + TypeScript + Tailwind CSS). It follows the Oriental Brutalismo look; the accent color is `--color-primary` in `src/style.css`. It implements, and is the place to copy from for:

- Reviews: `src/lib/reviews.ts`, `src/components/reviews/` (list, form with photos, eligibility, edit and delete) and `src/lib/seo.ts` (`aggregateRating`).
- Sign in with Google: `src/lib/social.ts` (binding, start, exchange, errors) and `GoogleButton.vue`.
- Installments: the hint on the product page (`installmentHint` in `src/lib/api.ts`) and the options in `CheckoutView.vue`.
- Coupons (`CouponBox.vue`, `?cupom=CODE` links), price on request, subscriptions, order tracking and returns, the privacy flows, search, collections, tags, draft preview and your own pages from `theme.json`.

Two things the public API does not give a theme: the cart does not say what kind of coupon is applied (a free-shipping coupon shows `discount_cents: 0` until checkout) or which items it covers, and the product list has no sort or price filter (the bundled catalog sorts in the browser over up to 300 products).
