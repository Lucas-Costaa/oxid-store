# Changelog

Notable changes to OxidStore. The format follows [Keep a Changelog](https://keepachangelog.com/).

## Unreleased

### Added

- Affiliate products display photos, a description, and a Buy button on catalog cards and product pages that sends shoppers to the marketplace using the owner's affiliate link. Catalog cards omit stock badges for affiliates. The MCP catalog tools include an example for creating an affiliate listing and attaching its photos. Migration `m20250224_000430`: back up the database before you update.
- Category tree: a collection can sit under another (up to three levels) and have an image. A category page and a coupon for it include its subcategories; deleting one moves its subcategories up. The store menu, catalog page and breadcrumbs follow the tree. Migration `m20250223_000420`: back up the database before you update.
- Payment plugins can use the gateway's own card fields (`card_token_form`, today Mercado Pago): the card goes from the browser to the gateway and the store only gets a one-time token. `requires_address` gives them the delivery address.

### Fixed

- Admin: opening or reloading the panel on the dashboard no longer shows the owner the operator menu.

- Products converted to affiliate listings are excluded from inventory totals, stock alerts, and shipping quotes, even when a cart still references a former SKU.

## 0.0.18-beta · 2026-12-14

### Added

- Product sync from an ERP: integration plugins get the `upsert_product` action. A known SKU gets the new price, cost, GTIN, NCM, weight and size; an unknown one becomes a draft product, or a variant of the product of its `parent_sku`. It is a grant of its own, approved by the owner.

### Fixed

- `set_variant_stock` accepts the SKU in any case.
- Accented names keep their letters in addresses: "Acessórios" becomes `acessorios` instead of
  `acess-rios`. Addresses already saved do not change.

## 0.0.17-beta · 2026-12-13

### Added

- Invoices issued by an ERP (the core never issues one). Plugins of type `integration` get a new grant, `invoice_data` (customer name and CPF or CNPJ, address, items with NCM and GTIN, amounts), approved on its own: a plugin approved for `order_details` does not receive the document. New action `record_invoice`, routes `PUT /api/v1/admin/orders/{id}/invoice`, MCP tool `record_order_invoice`, `invoice` on the order in the admin and storefront APIs, event `invoice.updated`, e-mail `order.invoice`, a card in the Admin order page and in the bundled storefront. Migration `m20250222_000410`.
- Store setting `require_customer_document`: checkout always asks for a valid CPF or CNPJ. Off by default. The payment plugin receives it only when it asks for it.
- Integration plugins can answer an event with a `note` for the owner, shown with the event in the plugin page.
- Integration plugins can declare `oauth_callback`, so their webhook address answers the `GET` of an OAuth authorization. Plugin storage keys that start with `secret:` are encrypted in the database.

### Changed

- The bundled storefront checks the CPF or CNPJ digits before sending the order.
- Documentation site: per-page search titles and descriptions, canonical and social tags, structured data, `sitemap.xml`, `robots.txt`, `llms.txt`, last-updated dates and addresses without `.html` (the old ones still open).

## 0.0.16-beta · 2026-12-13

### Added

- Marketing opt-in on the customer account: a box at signup, at checkout (guests too) and on the account page, off by default, stored with date and origin, and withdrawable. It is in the customer's data export, shown on the customer page of the Admin, and removed with the account. New routes `GET` and `PUT /api/v1/storefront/account/marketing`, and `marketing_opt_in` on signup, code sign-in and checkout. Migration `m20250219_000380`.
- Plugin outbound requests are logged by destination and size (never paths, headers or bodies), on the plugin's page, in `GET /api/v1/admin/plugins/{slug}/outbound` and in the MCP tool `list_plugin_outbound`. Kept for 90 days. Migration `m20250220_000390`.
- A plugin may export `self_test`: the core calls it in a new version before it replaces the running one, and keeps the old one when it fails.
- Plugins of type `integration` can read orders and products: `"read": ["orders", "products"]` in `capabilities`, with the host functions `read_orders` and `read_products`. Pages of up to 100 records with a cursor. Orders carry no name, e-mail, address, document or payment data, and products carry no cost. The approval screen lists each kind in plain words, and an update that adds one needs a new approval.
- Each plugin run that reads store data, carts included, now writes one Audit Log entry (`plugin_data.read`) with the number of records.

### Changed

- `read_carts` (and `marketing_consent` of `read_customer_cart`) follows this opt-in instead of the cookie choice. Nothing is copied from cookie choices: after updating, plugins see no abandoned cart until customers opt in. Custom themes need to add the box.
- A plugin that reads store data reaches only the hosts the owner approved by turning it on, and cannot use host patterns such as `*.example.com`. Plugins already on keep their current hosts.
- Plugin HTTP redirects are followed only to allowed hosts.

## 0.0.15-beta · 2026-12-13

### Fixed

- Admin Settings: **Save** did nothing (the browser console said `An invalid form control ... is not focusable`), for example when saving the shipping origin ZIP, in stores with an installment rule starting at 1x. The hidden installment fields required 2 or more and blocked the whole form. They now accept 1x, are no longer part of the store form, and an invalid field in another tab opens that tab.

## 0.0.14-beta · 2026-12-13

### Fixed

- Uploading a theme `.zip` over 2 MB failed with `Error parsing multipart/form-data request`, because the route kept the default request size limit of the server. The same happened to plugin packages, library images and product images. Each upload now accepts its own maximum (theme and plugin package 50 MB, image 10 MB), and a file that is too big is refused with a message that says the maximum.
- Bundled storefront: after signing out, or signing in with a second account, checkout answered "not found" because the browser kept the previous account's cart. The cart is now cleared on sign-out, and a cart of another account is copied to a new one.
- Bundled storefront: the checkout sent only the recipient name as the shipping address, so orders for physical products were saved **without street and ZIP code**, and stores with a shipping plugin refused them (`shipping_address.zip is required`). Present since 0.0.4-alpha. Check the address of open orders and ask the customer for it.

### Added

- Bundled storefront: the order page shows the photo of each item, and the items of the order page and of the checkout summary open the product. The storefront order endpoints return `product_slug` and `image_url` per item.
- Buying without an account keeps working, and the orders can now be followed: once the customer proves the e-mail (password link, sign-in code or Google), the guest orders made with that address move to their account. **Forgot my password** creates the account for someone who only bought as a guest. Migration `m20250218_000370` adds an index.
- Bundled storefront: the checkout shows "Calculando o frete..." while the quote is on the way, and ignores a late answer for a ZIP code the customer already changed.

### Changed

- Reviews: a physical product can only be reviewed after the order is **delivered** (marked in the Admin, or confirmed by the customer). A digital product still only needs a paid order.
- Bundled storefront: back to the classic light look (Plus Jakarta Sans, stone palette), keeping the features added in 0.0.13-beta. The dark Oriental Brutalismo look is now a separate theme you can upload or fork: [oxid-store-storefront-template](https://github.com/oxid-store/oxid-store-storefront-template).

## 0.0.13-beta · 2026-12-13

### Added

- Bundled storefront: product reviews. Stars and count on product cards and pages, the review list with a histogram, pagination and photos (opened in a viewer), the store's reply, and, for a customer who bought the product, a form with stars, title, text (10 to 2000 characters) and up to 3 photos checked in the browser (type and 5 MB). The customer sees the review as "waiting for approval" and can edit or delete it. The product page JSON-LD gets `aggregateRating` when there is an approved review. Nothing shows while reviews are off in the store.
- Bundled storefront: **Sign in with Google** button on the account page when the store lists `google` in `social_logins`. It makes the `binding` with `crypto.getRandomValues`, keeps it in `sessionStorage`, trades the `login_code` on return, cleans the address bar and shows a clear message for `denied`, `email_not_verified` and `login_failed`. `/account?next=/p/slug` sends the customer back to the page they came from.
- Bundled storefront: a line under the price of a product ("or up to 10x of ... interest free") when the store's installment rules offer more than 1x; at checkout the installments are a list of options with the value of each installment, the total with interest and an "Installment fee" line in the summary.
- Bundled storefront: catalog filters live in the address (`q`, `manufacturer`, `tag`, `sort`, `stock`, `page`) and show as removable chips; product tags link to the catalog; a sticky buy bar on phones; a photo viewer with zoom for the product gallery (keyboard, swipe, double tap); a checkout progress bar with inline field errors; a coupon box shared by the cart, the drawer and the checkout.

### Changed

- Bundled storefront: new look following Oriental Brutalismo (dark canvas, hairline borders, 4px corners, one red accent, uppercase display headings). The accent is one value, `--color-primary` in `storefront/src/style.css`. Routes and URLs are unchanged.
- Bundled storefront: coupon refusals (first purchase only, already used, enter your e-mail, minimum order, does not apply to the items, expired) show as plain sentences; a coupon whose discount is only known at checkout (such as free shipping) says so.

## 0.0.12-beta · 2026-12-12

### Added

- Coupons: **First purchase only** and **Uses per customer**. A first-purchase coupon works only for a customer with no paid order; the limit counts the orders of one customer (by account when signed in, else by the e-mail of the order) and ignores canceled orders and expired reservations. The check runs at checkout in the same transaction as the use count, so two orders at the same time cannot both pass. The cart tells the theme (`discount_first_order_only`, `discount_max_uses_per_customer`); the refusals have clear messages, shown by the sample storefront. In the Admin form and list, in the API and in the MCP tools. Old coupons behave as before. Several e-mail addresses can get around it: it limits abuse, it does not stop a determined person.
- AI guide: a "Coupons" section with scope, dates, first purchase, uses per customer and two examples.
- Development harness: the `coupon-first-order.sh` scenario.
- Sign in with Google for customers, built into the core as a generic OpenID Connect login (authorization code with PKCE, `state` and `nonce`; Google is the first provider). In the Admin, **Social login** takes the Client ID and Client Secret (the secret is write-only and stored encrypted) and shows the redirect URI to register at Google. The public settings list the active providers in `social_logins`, so a theme knows whether to show the button; with it off or incomplete nothing appears and the e-mail sign-in is untouched. New routes: `GET /storefront/auth/google/start`, `GET /storefront/auth/google/callback` and `POST /storefront/auth/exchange`. The browser comes back to the theme with a one-minute, single-use `login_code`, never with the session token. A Google account is linked to an existing customer by e-mail only when Google says the e-mail is verified. The MCP can read the settings and turn the login on or off, but never read or set the secret. Needs a migration (new tables, everything off); no data is rewritten.
- Product reviews. Off by default: turn on **Accept customer reviews** on the new **Reviews** screen in the Admin. Only a signed-in customer with a paid, processing, shipped or delivered order that has the product can review it (checked on the server), once per product, with 1 to 5 stars, a text of 10 to 2000 characters and up to 3 photos (JPEG, PNG, WebP or GIF, 5 MB each; the type is read from the file, and location and camera data are removed from JPEG and PNG). Every review waits for your approval; editing a review sends it back to pending. In the Admin you approve, reject, reply publicly or delete, with a pending counter in the menu. The public API lists approved reviews with an average, a count and a histogram, and products carry `avg_rating` and `review_count`. New MCP scope `reviews` with the tools `list_reviews`, `get_review`, `moderate_review`, `reply_review` and `delete_review` (existing tokens need the new scope), and the `reviews_enabled` setting in `update_store_settings`. Deleting or anonymizing a customer deletes their reviews and photos. Customers and addresses are limited per address and per customer.
- Development harness: the `reviews.sh` scenario.

### Security

- Sign in with Google, pre-hijack: when Google links to an existing customer who registered with a password and never proved the e-mail, the password is removed and every session ends, in the same transaction as the link. The e-mail counts as proven after a code sign-in, a password reset or a Google sign-in; customers who already had Google linked are treated as proven. Others lose their password once and can use the e-mail code, Google or "forgot password".
- Sign in with Google, login CSRF: `GET /storefront/auth/google/start` now requires `binding` (random, 32 to 128 URL-safe characters, made by the theme and kept in `sessionStorage`), and `POST /storefront/auth/exchange` requires the same `binding` in the body. Only a hash is stored; a missing or wrong binding is refused like an invalid code and the code is consumed. Themes that offer the Google button must send it (see the Storefront guide). Needs a migration (two columns and a small table; sign-ins in progress during the update must be started again).

### Fixed

- MCP: `create_discount` now accepts `starts_at` and `ends_at` (ISO 8601 with offset; on update, null or omitted clears them) and checks that the end is after the start; `update_discount` accepts `free_shipping`; `list_discounts` returns the dates.

## 0.0.11-beta · 2026-12-11

### Changed

- Admin Settings is now split into tabs: Store, Checkout and payments, Shipping, Notices, Appearance and account, and System. The open tab stays in the address (`?tab=`), so a reload or a link keeps it. Nothing else changed: the same fields are saved by the same buttons, and edits are kept when you switch tabs.
- Price on request: the contact is now a link instead of a WhatsApp number. In Settings, "Link to ask for prices" takes a WhatsApp chat (`https://wa.me/...`), an e-mail (`mailto:`), a phone (`tel:`) or any page, and can use `{product}`, `{url}` and `{slug}`. The store fills in the product for e-mail and WhatsApp links. A saved WhatsApp number becomes a `wa.me` link on update; `whatsapp_number` keeps working in the API for themes that still read it.

### Added

- Development harness: the `installments.sh` scenario covers card installments (options, fee, rounding, minimums, shipping and coupon order, what the plugin receives), with a second fake payment package that declares `supports_installments`.

## 0.0.10-beta · 2026-12-11

### Added

- Coupons can apply only to chosen products, products with a tag, or categories, in the Admin and the MCP tools.
- Development harness (`scripts/harness/`): one command starts a throwaway store with its own database, a free port and fake payment and shipping plugins (`examples/plugin-harness-*`), seeds sample data through the API, and runs scenarios that check the "no plugin installed" rule, coupon scope, draft preview and customer isolation.
- Card installments: in Settings, "Card installments" takes ranges of installments with the fee
  charged to the customer, a minimum installment value and a minimum order value. With no rule,
  cards charge in one payment, as before. The checkout shows the options and the server works out
  every amount; the fee is part of the order total and appears as "Installment fee" on the order and
  in the e-mails. Payment plugins receive `order.installments` (see the plugins guide). Installments
  are offered only when an active payment plugin that takes cards declares `supports_installments`
  in its manifest; otherwise the storefront shows 1x only, the Admin explains why, and the core
  refuses more than one installment.

### Changed

- The share image (og:image) of the home and of every page without an image of its own is now the
  store logo. Products and collections keep their own image. SVG logos are skipped.

### Fixed

- A shipping plugin that fails no longer blocks the checkout and no longer shows its internal error to
  the shopper. The failure is logged on the server. The shipping quote lists no rate for that plugin
  and carries a generic message; other shipping plugins keep working. A checkout that depends on the
  failed plugin answers 503 `shipping_unavailable` with the same generic message.

## 0.0.9-beta · 2026-12-11

### Fixed

- The e-mail "Customer sign-in code" had no name in the Admin e-mail list.

## 0.0.8-beta · 2026-12-11

### Added

- Preview a product as the store shows it, even as a draft: the button "View in store" on the
  product page of the Admin opens a one-hour link for that product only. The page shows a notice,
  cannot be bought and stays out of search, sitemap and feeds.

### Changed

- Sign-in by code for customers is on by default (password or code). It shows in the store once
  e-mail delivery is set up; until then customers use the password.

## 0.0.7-beta · 2026-12-11

### Added

- Product tags: free labels that cross categories (a franchise, a theme). Set them in the product
  form or with the MCP tools, and filter the product list by tag.
- Sign-in by code for customers: in the store settings, customers can sign in with a code sent by
  e-mail, besides or instead of a password. A new address gets an account on its first sign-in. The
  Admin keeps its password.
- Price on request: a product can hide its price and offer a WhatsApp link. It cannot be bought
  online. Set the number in the store settings.

## 0.0.6-beta · 2026-12-11

### Changed

- The MCP commands in the Admin register the server under the store name.

## 0.0.5-beta · 2026-12-11

### Added

- Coupon links: a store address with `?cupom=CODE` (or `?coupon=CODE`) applies the coupon to the
  cart by itself.

## 0.0.4-alpha · 2026-12-10

### Security

- A very large quantity could overflow a cart line into a negative number and lower the order total.
  Quantities are now limited to 10,000 per item and checked again at checkout.
- An order is attached to an account only when the customer is signed in. Knowing a cart id is no
  longer enough, and a signed-in customer cannot order with another customer's cart.

### Upgrading

- **Compose file:** download the new `docker-compose.yml`. The old one did not pass `PUBLIC_URL` to the
  store, so e-mails carried no download links.
- **Frontend on another domain:** production now allows only the store's own origin. Set
  `CORS_ALLOW_ORIGINS` (comma separated, or `*`) before upgrading.
- **Storage:** media, plugins, themes and logs now live in one folder. Update `docker-compose.yml`;
  files are copied on first start. See the
  [Deploy Guide](./docs/DEPLOY_GUIDE.md#_5-the-storage-folder).
- **Operators:** the `operator` role can no longer manage plugins, themes, store settings, legal
  pages or AI tokens. Review existing AI tokens.
- **Admin sessions:** everyone signs in to the Admin again. Scripts that used the storefront sign-in
  to call the Admin API must use `/api/v1/admin/auth/login` or an API token.
- **Themes:** add the `/account/reset-password` page. Keep the mount element empty and use
  `/p/{slug}` and `/c/{slug}`. Unknown products and collections now answer `404`.
- **Themes:** add the cookie notice, `/privacy`, `/terms` and the data controls in the account (see
  the Storefront Guide).
- **Themes:** show tracking and let customers request returns (see the Storefront Guide).
- **Database password:** installs that relied on the old default password must set
  `POSTGRES_PASSWORD` in `.env` to the current password.
- **Product feed:** `/feeds/products.xml` is off by default. Turn on Google Merchant Center in
  Admin → Plugins if you use it.
- **Checkout API:** `shipping_cents` and `discount_cents` sent by the client are ignored. Send
  `shipping_service_code` and `shipping_plugin_slug`.

### Added

- AI chat in the Admin (store owner only), answered by the active `ai` plugin. It uses the store
  tools, asks before anything that changes the store, hides customers' personal data by default and
  is recorded in the Audit Log as the AI chat. The first provider is the Claude plugin.

- Team management with `admin` and `operator` roles, and changing your own password in the Admin.
- OpenAPI 3.0 description at `/api/openapi.json` and a Store Owner Guide.
- Customer accounts, addresses and order messages.
- Audit log, stock history and signed outbound webhooks.
- Categories, manufacturers, plugin and theme versions.
- Cost, GTIN, NCM and origin per variant; customer document and phone; external ids.
- Admin menu search, dashboard of pending work and tabbed product editor.
- Dashboard tabs: alerts (stock, waiting orders, refunds, e-mails, a fall in sales), sales of 7, 30
  or 90 days compared with the period before, and stock to restock or standing still. The same data
  is in the API and in the MCP tools `get_sales_report` and `get_store_alerts`.
- Alerts behind a bell on every Admin page, with the reason of a failed e-mail and a dismiss button.
- Product margin table in the sales report (`products_margin` and `items_without_cost` in the API,
  MCP `get_sales_report` and Dashboard → Sales).
- Daily e-mail summary of critical alerts sent to active admins, with an `alert_digest_enabled`
  toggle in store settings.
- CSV export of orders, customers and products.
- A digital product can be sold by subscription only (`subscription_only`): no single purchase, no
  cart, and no price in the product feed or the page metadata. Themes should show only the plans.
- Optional license keys per sale for digital products (`license_mode`: `none`, `generated`, or
  `list`), delivered on the order page and in the downloads e-mail, revoked on refund or
  cancellation, with shortage alerts (`license_keys_out`), `license.assigned` event, Admin pool
  management and MCP `add_license_keys` tool.
- A renewal notice for subscriptions (`subscription.renewal`), with amount, date and payment link,
  in place of the "order received" e-mail.
- Guest orders show the buyer's e-mail in the Admin, and wide tables no longer push the page sideways.
- Log files in `storage/logs/`.
- E-mail delivery by SMTP or an `email` plugin, and order e-mails.
- Code on new devices for the Admin, remembered devices and a server command for recovery.
- Password recovery for customers and admins.
- Search and AI metadata written into theme pages, `robots.txt`, `sitemap.xml`, `llms.txt`, a
  product feed and a setting for AI crawlers.
- Privacy: cookie consent, legal pages edited in the Admin, data download and account deletion with
  order anonymization, and the `customer.deleted` event.
- After-sales: shipments with tracking, return requests with approval and restocking, and refund
  records, in the Admin and in the customer account.
- `ai` plugin type and provider contract (`chat` export for messages, tool calls, usage, and
  provider errors), scoped tool catalog shared with MCP, and Admin plugin test support.
- `integration` plugin type: domain events, inbound webhooks, scheduled tasks and validated
  actions, with an example in `examples/plugin-hello-integration`.
- Optional `refund_payment` export for payment plugins.
- Order e-mails list the products with images, totals, address, payment method and a link to the
  order.
- E-mails when an order is being prepared, when a return arrives and when a refund is made.
- Subscriptions paid by card can be renewed automatically with the gateway's token.
- Events `shipment.updated`, `return.requested`, `return.updated` and `refund.updated`.
- AI-first catalog import over MCP: preview, confirmation, drafts for new products and undo,
  also for bulk price and stock updates, plus a catalog health check and an Imports screen.
- Themes can declare their own pages in `theme.json`; the core adds metadata and sitemap entries.
- Bundled storefront: mega menu, story, FAQ, returns, delivery and contact pages, favorites,
  recently viewed products and a 404 page.
- Rate limits for sign-in, registration, password change and coupon attempts.
- CI for pull requests, contributor agreement and security policy.

### Changed

- Routes are declared in `core/src/routes/`.
- Licensed under AGPL-3.0; storefront and examples under MIT.

### Fixed

- Shipping and discount amounts are calculated by the server.
- A cart can no longer be created in a currency other than the store's.
- The production command that creates the first admin in the Deploy Guide.
