# Roadmap

Planned work, in execution order. Nothing here is available until it appears in the other guides.

## Product rule

The core holds the data, the business rules and the events that every store needs. Anything that
talks to a specific outside service (carrier, ERP, payment gateway, e-mail vendor) is a plugin.
Open protocols that any provider accepts, such as SMTP, belong to the core.

OxidStore aims to be a standard e-commerce platform: secure, built to scale, managed with AI, and
customized only through plugins and storefronts, never by forking the core.

## Phase 1 · Structure (done)

- [x] **Single `storage` folder** mounted at `/data/storage`, with `media/`, `plugins/`, `themes/`
  and `logs/`. `/media` serves only `media/`. Files from the old volumes are copied on first start,
  without deleting the source.
- [x] **Log files** with rotation in `storage/logs/`, in addition to the console.
- [x] **Route files:** `core/src/routes/api.rs` and `web.rs`. Controllers keep only handlers. URLs do
  not change.

Done when: an existing install upgrades without losing files, no log is reachable over HTTP, and the
list of routes before and after is identical.

## Phase 2 · Foundations (done)

- [x] CI on every pull request: backend tests, Admin and storefront builds, migrations up and down.
- [x] Production deploy guide: generate secrets with shell commands (a `.env` file does not run
  `$(openssl ...)`), start from production values, back up and restore database, `storage/` and
  `ENCRYPTION_KEY`.
- [x] Documentation fixes: the `CHANGE_ME_BASE64` step and the MCP tool count and scopes in the
  README, and `PLUGIN_ENCRYPTION_KEY` in the architecture guide.
- [x] Restricted CORS in production and rate limiting, starting with authentication.
- [x] Contributor license agreement, changelog and a policy for reporting vulnerabilities.
- [x] Confirm how `POST /storefront/carts` treats a client-sent currency, and fix it if needed.

## Phase 3 · E-mail and account security (done)

- [x] SMTP delivery in the core, configured in the Admin, plus an `email` plugin type for vendor APIs.
- [x] Admin sign-in code on a new device: 6 digits, 10 minutes, 5 attempts, stored hashed.
- [x] "Remember this device" for 30 days, with a list to revoke devices.
- [x] The code appears in the log in development. In production only with
  `ADMIN_LOGIN_CODE_IN_LOG=true` (off by default, with a warning in the Admin).
- [x] Server command that issues a code when e-mail is down.
- [x] Password recovery and transactional e-mail for orders.

## Phase 4 · SEO and GEO (search engines and AI answer engines) (done)

Themes stay static (Vue or any other stack) and are still uploaded as a `.zip`.

- [x] The core renders title, description and Open Graph tags into the theme's `index.html`.
- [x] Structured data for products and the organization, and page text as HTML matching what
  shoppers see.
- [x] `sitemap.xml`, `robots.txt`, `llms.txt` and a machine-readable product feed.
- [x] Store setting to allow or block AI crawlers.

Externally hosted frontends handle their own SEO through the public API.

## Phase 5 · Privacy (LGPD and GDPR) (done)

- [x] Cookie notice in the default storefront and the sample, with accept, reject and preferences.
  Analytics scripts load only after consent, and consent is recorded.
- [x] Privacy policy and terms pages editable in the Admin.
- [x] Customers can download their data and delete their account. Orders are anonymized, not
  deleted, because of tax record obligations.

## Phase 6 · After-sales and integrations

| Core | Plugin |
| :--- | :--- |
| Shipment on the order: carrier, tracking code, link and status, editable by hand | Labels and tracking updates (carrier) |
| Return request, reason, approval and restocking | Reverse logistics (carrier) |
| Refund record | Money refund (payment gateway) |

- [x] `integration` plugin type: receives domain events, returns a limited set of actions validated
  by the core, accepts inbound webhooks and runs scheduled tasks.
- [x] Shipments, returns and refunds.
- [x] The customer confirms receipt: a shipped order becomes delivered from the order page
  (`POST /api/v1/storefront/orders/{id}/received`), which opens the return window.
- [x] Order status `returned`: set by the core when the returns received cover every unit of the order,
  so the status says the goods are back in the store. It does not depend on refunds, which can be partial.
- [x] The customer cancels a paid order from the order page until it enters preparation: the units go
  back to stock and the payment is refunded. From preparation on the customer asks the store, through
  the order conversation.
- [x] Canceling a paid order from the Admin, before preparation, refunds it through the payment plugin
  (`refund: false` in `PATCH /api/v1/admin/orders/{id}/status` or the `update_order_status` MCP tool
  skips it). The cancellation stands even if the gateway fails; the refund record shows the failure.
- [x] Invoices through an ERP: an optional setting to require CPF/CNPJ at checkout, the
  `invoice_data` grant and the `record_invoice` action for `integration` plugins, the invoice on the
  order in the Admin, the customer's page, the API and MCP, and an e-mail when it is authorized. The
  core never issues invoices.

## Phase 7 · Complete default storefront

- [x] Mega menu, story, FAQ, returns, delivery and contact pages, favorites, recently viewed
  products and a 404 page.
- [x] Themes declare their own pages in `theme.json`, with metadata and sitemap entries.

## Phase 8 · AI-first administration (done)

The store owner manages the store by talking to an AI connected through MCP.

- [x] Catalog import from any spreadsheet: the AI reads the file where it is, maps the columns and
  sends the rows. The core checks them, shows what would be created, updated or refused, and applies
  only what was confirmed. Repeating an import does not duplicate products.
- [x] Bulk price and stock updates with the same preview and confirmation.
- [x] Catalog health check for the AI: missing images, descriptions, GTIN or NCM, and odd prices.

## Phase 9 · Team and developers (done)

- [x] Several Admin users with roles.
- [x] OpenAPI reference and a store owner guide.

## Phase 10 · Plugin data and capabilities

Plugins stay in the sandbox and never touch the database. They get a small set of capabilities that
the core runs for them, and the store owner approves each one when installing or updating.

- [x] Capability `storage` in the manifest, for `integration` plugins. The store owner approves it
  on install; an update that adds it needs a new approval.
- [x] Capability `read` in the manifest, approved by the store owner (`carts` first).
- [ ] Capability `actions`, with the same review.
- [x] Isolated plugin storage (`plugin_data`) through host functions `store_get`, `store_set`,
  `store_delete` and `store_list`, with a quota, size limits, a call limit per run and one Audit Log
  entry for each run that writes. The core sets the plugin id; a plugin cannot read another
  plugin's data. Example: `oxid-store-plugin-storage-demo`.
- [x] Read access through a host function, not SQL: `read_carts` returns abandoned carts, only for
  customers who opted in to marketing on their account.
- [x] Marketing opt-in on the customer account (signup, checkout and account page, with date and
  origin, off by default), used by `read_carts` instead of the cookie choice. Required before any
  plugin sends marketing messages by itself.
- [x] Read access to orders and products: `read_orders` and `read_products`, paginated, without
  personal data or cost, one approval per kind.
- [x] Admin panels from plugins, first slot `customer.detail`: a plugin declares the slot and
  describes the panel as JSON blocks (`text`, `notice`, `stats`, `table`). The Admin draws it as a tab
  of the customer screen with fixed components, so a plugin never ships interface code.
- [ ] More Admin slots (`order.detail`, `product.detail` and a page of its own), buttons that call
  the plugin, and written rules for where and how a plugin may add things to the Admin.
- [x] Safe plugin updates: `data_version` and `migrate(from, to)` with a data copy first, automatic
  rollback of data and files if it fails, and a confirmation when going back to an older data format.
- [x] A test call of the new version before it replaces the running one (the optional `self_test` export).
- [x] Approval screen that lists `storage`, `read`, order data and Admin panels in plain words,
  marks what is new on an update, and warns when a plugin reads customer data and may contact an
  outside host. Plus an author guide (ask for the least, expand first, remove later).
- [x] Example plugin `abandoned-carts` (`oxid-store-plugin-abandoned-carts`): finds stale carts, keeps a
  work queue, lets a CRM pull it and clears it when the customer is deleted. Sending to a CRM by
  itself waits for the outbound request log below.
- [x] Data leaving the store: outbound requests logged by destination and size, and a rule that a
  plugin with `read` can only reach hosts the owner approved. A reviewed and signed plugin registry
  comes later, as an extra layer and not the only defense.

## Phase 11 · Digital products

Sell files and access without shipping: e-books, courses, software, templates and license keys.

- [x] Product type `digital`: no shipping step, no address required at checkout, unlimited stock.
- [x] Private file storage for the product files, under `storage/private/`. They never live under
  the public `/media` folder. Large files on a `storage` plugin (S3, R2, MinIO) come later.
- [x] Delivery after payment: the buyer gets download links that are signed, expire after 7 days
  and have a download limit (`DOWNLOAD_MAX`, 5 by default). Links appear in the order page and in
  the order e-mail (the e-mail needs `PUBLIC_URL`).
- [x] Re-download from the customer account: the order page shows the downloads left and issues
  new links.
- [x] Optional license key per sale: generated by the core or taken from a list the owner uploads.
- [x] Refunds and canceled orders revoke access. Access is checked on every download.
- [x] Mixed carts: shipping applies only to the physical items.
- [x] Admin and MCP: upload and attach files, give downloads back, close or reopen access.
  The Admin can also e-mail the links again. Still open: set the expiry per product.
- [x] Domain events `download.granted` and `download.revoked` for webhooks and plugins.
- [x] Abuse limits on downloads (30 a minute per address). Deleting a customer's
  account closes the links of their orders. Still open: a `storage` plugin for the product files.

## Phase 12 · Subscriptions

The core manages the subscription. A payment plugin only charges and reports the result. The core
never stores card data.

| Core | Plugin |
| :--- | :--- |
| Plans, subscriptions and their state (active, past due, paused, canceled) | The recurring charge at the gateway (card token, recurring Pix) |
| Next renewal date and one order per billing cycle | Result of each charge, sent back as a webhook |
| Retry schedule after a failed charge, then suspension | Gateway-specific retry rules |
| Access to digital products while the subscription is active | |

- [x] Plans: price and billing period (week, month, year), for digital products. The plan's price
  is copied to each subscription, so a price change only affects new subscribers.
- [ ] Trial period, and plans that give access to several products.
- [x] Subscription lifecycle: start (the first payment activates it), renew, pause, resume, cancel at
  the end of the period or now. Still open: change plan.
- [x] Renewal creates an order each cycle, three days before the period ends, so reports, refunds
  and after-sales keep working. The customer pays it from the order page and gets the usual
  new-order e-mail.
- [x] Failed charges: an unpaid renewal turns the subscription past due when the period ends, and
  it is canceled after 7 days. The customer gets an e-mail at each step, and access to digital
  products closes with the subscription. Still open: automatic retries (they need the plugin).
- [x] Customer account: see the next charge, pause, resume and cancel. Still open: change the
  payment method.
- [x] Admin and MCP: plans, list and filter subscriptions, pause, resume and cancel. Still open:
  change plan and see the renewals of one subscription.
- [x] Recurring charges: `create_payment` with a saved card token (`save_card`, `card_token`); the
  usual payment webhook confirms them.
- [x] Domain events `subscription.created`, `subscription.renewed`, `subscription.past_due` and
  `subscription.canceled`.
- [x] Price changes apply to new subscribers, and existing ones keep their price.
- [x] Notice e-mail before a renewal.

## Phase 13 · E-mail plugins

The core already sends e-mail over SMTP and accepts `email` plugins for vendor APIs. This phase adds
the first two official ones, each in its own repository.

- [x] Plugin [`oxid-store/oxid-store-plugin-ses`](https://github.com/oxid-store/oxid-store-plugin-ses)
  for Amazon SES: region and access key as settings, the secret key stored encrypted, and
  `email.*.amazonaws.com` as the only allowed host. Requests are signed with Signature Version 4,
  checked against the AWS test vector. The core now passes `amz_date` and `date_stamp` to
  `send_email`, because a plugin has no clock.
- [x] Plugin [`oxid-store/oxid-store-plugin-resend`](https://github.com/oxid-store/oxid-store-plugin-resend)
  for Resend: API key as a secret setting, and `api.resend.com` as the only allowed host.
- [x] Both send the store's transactional e-mail (order, account and password recovery) through the
  existing `send_email` contract, with the sender address and name taken from the store settings.
- [x] A failed send is reported to the Admin with a clear reason (refused key, rejected message,
  rate limit, outage), and the plugin never logs the message or repeats it in an error.
- [ ] Test with each provider's sandbox or test mode. Done so far, against the real APIs with false
  keys: wrong key and missing settings. Still open: delivered and rejected address (they need a
  verified account), and a provider outage.

## Phase 13b · E-mail templates and branding

The e-mails the store sends today are plain text with fixed wording. The owner should be able to
make them look like the store, without a marketing tool.

- [x] Branding: a logo and one brand color in the store settings, used in a standard HTML layout.
- [x] An "E-mails" area in the Admin to edit the subject and text of each transactional message
  (order received, paid, shipped, delivered, canceled, sign-in code, password reset, downloads and
  subscription notices), with variables such as `{order}` and `{total}`, a preview, a reset to the
  default wording and a test send.
- [x] E-mail plugins get an `html` field next to `text`, and SMTP sends both. Plugins that ignore
  `html` keep working with the text.
- [ ] Not included: campaigns and newsletters. A CRM or marketing tool does that, as an
  integration plugin, and it needs the marketing opt-in of Phase 10 first.

## Phase 13c · E-mails from the storefront theme

The storefront theme can carry the store's e-mails, so the same person who builds the look of the
store builds the look of its e-mails. The store's own wording stays as the fallback.

- [x] A folder `emails/` in the theme: `emails/<key>.html`, named after the key of the message
  (`order.paid`, `password_reset`, and so on). An optional `emails/_layout.html` holds the header,
  footer, `{logo}` and `{color}`. The core only replaces `{variables}`: no code or logic runs in a
  template, and the values are escaped. The file name must be a known key, so nothing outside the
  folder can be read. A ready-made example is part of the sample storefront, written with inline CSS
  and tables so it works in mail clients.
- [x] Which wording wins, for each message: the theme file; else the text edited in the Admin; else
  the built-in text. The plain-text part is always sent too.
- [x] The Admin shows where each message comes from (theme, edited here, built-in). When it comes
  from the theme, a note names the file, and the preview and the sample send use it. The subject
  and the plain text still come from the Admin or the built-in wording.
- [x] Switch each message on or off. A store that sends its own e-mails from a CRM through the order
  webhooks would otherwise send the customer the same notice twice. A switched-off message is not
  sent and not queued. The sign-in code and the password reset cannot be switched off. The general
  "order e-mails" switch keeps working, and each change is written to the audit log.

## Phase 14 · AI chat in the Admin

The store owner talks to an AI inside the Admin, with their own account at the AI provider. The
chat uses the same tools as the MCP server, so it can do what an MCP client can do, under the same
scopes and the same audit.

| Core | Plugin |
| :--- | :--- |
| Chat screen, conversation history, tool execution and confirmation cards | One `ai` plugin per provider: Claude, OpenAI, Gemini, or any OpenAI-compatible server (local models included) |
| Scopes, rate limits, spending cap and the Audit Log | The call to the provider's API |

- [x] Chat screen in the Admin, showing each tool call. Only the store owner can use it, and the
  conversation stays in the browser tab. Still open: stream the answer and keep the history in the
  store.
- [x] Plugin type `ai`: the contract between the core and a provider (messages and tool calls in,
  answer and tool calls out). Providers are plugins, in line with the product rule above.
- [x] The owner's own API key, stored encrypted like other plugin secrets and never sent back to the
  browser. The core makes the request, not the browser.
- [x] Same tools as MCP. Every action that changes something shows a confirmation card with what
  will happen, and runs only after the owner accepts it. Tools that carry secrets or export
  personal data are not offered.
- [ ] Each staff role sees only the tools its role allows (today the chat is for the owner only).
  Done: the Audit Log records the AI chat as the actor, with the staff member who asked.
- [ ] A monthly spending cap. Done: 20 messages a minute and at most 8 steps per message.
- [x] Privacy: the screen says that data goes to the provider, and personal data (e-mail,
  document, phone, address) is hidden from tool results unless the owner switches that off. Text
  that customers typed freely may still hold personal data.

## Phase 15 · Asaas payment plugin

The first store to go live is the owner's own, and it charges through Asaas. This plugin is the
first real payment gateway and proves the `payment` contract in production. It lives in its own
repository, `oxid-store/oxid-store-plugin-asaas`.

- [x] Core: the payment contract carries the payer. A payment plugin declares `payment_methods`
  (`pix`, `boleto`, `credit_card`) and `requires_document`; the checkout collects the method, the
  name and the CPF or CNPJ (checked by its digits) and sends them with today's date to
  `create_payment`. They are kept on the order and erased with the customer's account.
- [x] Checkout screens (the sample storefront and the one that ships with the core): the payment
  method choice, the CPF or CNPJ field, and the Pix QR code, boleto and card-link payloads.
- [x] Plugin of type `payment` for Asaas (v0.1.0, written and checked against the sandbox API with a
  false key; not yet run with a real sandbox key): Pix, boleto and credit card, created from the checkout
  with the customer's name and CPF or CNPJ.
- [x] Asaas webhook: the plugin checks the access token Asaas sends, and the core marks the order
  paid, overdue or refunded. Repeated notifications do not change an order twice.
- [x] Settings in the Admin: API key (secret), sandbox or production, and the webhook token.
- [x] Refunds from the order screen go through the plugin (`refund_payment`; boleto cannot be
  refunded by this plugin yet: Asaas uses another route for it, which is asynchronous).
- [x] Recurring charges for subscriptions with the saved card (plugin 0.4.0).
- [ ] Test a subscription and its renewal in the Asaas sandbox, and ask Asaas to enable tokenization in
  production.
- [x] Test the full flow in the Asaas sandbox: Pix paid, boleto paid, card refused, webhook sent
  twice, and a refund.

Done when the owner's store takes a real order through Asaas.

## Phase 15b · Card form inside the store

Paying by card without leaving the store matters for conversion and trust. Gateways differ: Mercado
Pago gives an embedded form that sends the card straight from the browser to the gateway (the store
only passes a token on); Asaas only takes the card through its API, so the card crosses the store's
server once. The plugin can offer both ways and the owner chooses.

- [x] Contract: a payment plugin declares `card_form` (optionally tied to one of its settings). With
  it on, `create_payment` receives the card, `remote_ip` and the payer's address. The core checks the
  card, refuses it for a plugin without the form, and never stores or logs it.
- [x] Checkout and order page of the storefront that ships with the core: card fields, and another
  try on the same order when the card is refused.
- [x] The same in the sample storefront.
- [x] Asaas plugin 0.3.0: the setting "own form or Asaas page" (page by default) and the charge with
  the card.
- [x] Asaas plugin 0.4.0: keeps the `creditCardToken` for recurring charges.
- [ ] Test refused and approved cards in the Asaas sandbox.
- [x] A hosted-fields contract (token instead of card) and the Mercado Pago plugin, the first to use it.
- [ ] Test the Mercado Pago plugin with test credentials.
- [ ] Saved cards for one-click purchases.

## Phase 16 · Several instances

- [ ] Run more than one core instance behind a load balancer: plugin files in shared storage, the
  job queue and cache in Valkey, and background workers that do not run twice.
- [ ] Load test checkout and stock reservation, and publish the numbers.
- [ ] Test with several OxidStore instances on the same server, and a way for instances on the same
  network to find out that the others exist.

## Phase 17 · Dashboard

- [x] Alerts, sales by period with comparison, and stock to restock.
- [x] Margin by product, once costs are filled in.
- [x] A warning outside the Admin (e-mail summary) for what is urgent.

## Later

- [ ] Better media library: folders, tags, moving or deleting several files at once, filters by type
  and date, and seeing where each file is used. Today it only searches by file name. Also through MCP.
- [ ] Google Drive and other integration plugins.
- [x] Google Merchant Center: built in, in Admin → Plugins, off until the owner turns it on.
- [x] Category tree with images.
- [x] CSV export of orders, customers and products.
- [ ] Taxes.
- [ ] Official server-rendered storefront template.
- [ ] Public wiki page: how to get the Google keys and set the redirect URI, with screenshots (also
  covers the other keys: payments, e-mail, shipping).

## Ideas · no priority

Written down so they are not lost. None of them has a date.

- [x] Development harness: one command starts a throwaway store (own database, own port, fake payment and shipping plugins) and runs scenarios for the "no plugin installed" rule, coupons, draft preview and customer isolation. Not wired into the GitHub workflows yet.
- [x] Product reviews: only buyers can review, the owner moderates in the Admin and through MCP,
  and the stars reach the product page and the search engine data. The API gives `avg_rating`,
  `review_count` and the data for `aggregateRating`; the sample theme still has to show them.
- [ ] Reviews: tell the owner when a review is waiting (a line in the daily alert digest), and let
  a customer vote a review helpful.
- [ ] Backup from inside the tool: the owner picks a destination (a folder on disk, or S3 and
  compatible services such as R2 and MinIO) and the store writes its backup there. It covers the
  database and the `storage/` folder, encrypted before it leaves, with a restore that is tested.
  The design is still open (database dump inside the image or in Rust, scheduling and retention,
  S3 as a storage plugin, restore flow). Until then, back up the database and `storage/` by hand.
- [ ] Draft preview for pages other than products (categories, institutional pages).
- [ ] Test storefront at its own address: serve a second storefront build (for example a new
  home) from the core under a signed link, kept out of search engines.
- [ ] Tags shown and filterable in the storefront.
- [ ] Limits against abuse on the public routes that have none yet (create cart, checkout, payment,
  shipping rates, ZIP lookup, order messages, subscribe), with the values set by environment
  variables; a tighter limit on payment against card testing.
- [ ] Optional proof of work (no cookie, no outside service) for sign-up, e-mail codes and
  checkout, switched on in the Admin; Cloudflare Turnstile as an alternative.
- [ ] Shop ready for shopping agents. Level 1: a public MCP for the shopper (search, product,
  bag, shipping, coupon), read only. Level 2: the agent creates the order and hands back the
  payment link for the person to pay. Level 3: delegated payment with limits and approval, once
  the open protocols are studied. Agents get their own key and limits instead of the visitor gate.
- [ ] Combos (bundles): sell several products as one offer, with its own price or a discount, and
  stock that is taken from the products inside. Shows in the cart as one line that lists what it
  holds; refunds and returns work per item.
- [ ] Bookings, for tickets and appointments (consultations, classes, events): a product that has
  dates and times, with a limited number of places per slot, the slot held while the customer
  pays (like the stock reservation) and released if the payment does not come. After payment the
  customer gets a confirmation with the date and a link to change or cancel within the owner's
  rules. Tickets can carry a code the owner checks at the door. Needs a plan for stores that have no
  payment plugin (a booking can be "request a time", paid later).
- [ ] Harness, next steps in this order: short output (one line per scenario) and a short guide for
  agents; run the harness in the GitHub checks; a migration scenario (old version to new, with data);
  abuse-limit scenarios; a fake Asaas server so the real Asaas plugin can be tested without an
  account; a mode that starts the published image so plugin and theme authors need only Docker;
  browser test of the sample theme.

## Last · Richer order e-mails

The order e-mails are short: the owner found the purchase e-mail dry. To be done when the owner sets
up the real store, adjusting these points as they come up.

- [x] List the products of the order (name, variation, quantity, price) and the totals, shipping
  address and payment method, as variables the text and the theme can use (for example `{items}`).
- [x] Product image next to each line in the HTML version.
- [x] A link to the order page.
- [x] The sample storefront's e-mails updated to use all of it.
