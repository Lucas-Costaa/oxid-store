# Store Owner Guide

Day-to-day use of an OxidStore shop. To install it, follow the
[Deploy Guide](./DEPLOY_GUIDE.md). Everything below happens in the Admin, at `/admin`.

## First Day

1. **Sign in.** The Admin may ask for a code sent by e-mail on a new device.
2. **Security & e-mail:** configure SMTP and send a test. Sign-in codes, password reset links and
   order updates depend on it.
3. **Settings:** store name, currency, language, shipping origin ZIP and analytics scripts. The
   screen has tabs (Store, Checkout and payments, Shipping, Notices, Appearance and account,
   System); the **Save store details** bar stays at the bottom of the first four.
4. **Privacy:** review the privacy policy and terms. The defaults are a starting point, not legal
   advice.
5. **Plugins:** install what you need for payment and shipping, fill in their settings and enable
   them. Read what each plugin asks to access before enabling it.
6. **Storefront:** keep the bundled theme or upload your own.
7. Place a test order from start to finish before announcing the store.

## Catalog

- A **product** has one or more **variants**. Price and stock belong to the variant, identified by
  its SKU.
- Only **active** products show in the store. Drafts are yours to review.
- **Collections** are your categories: they group products for menus and the home page. Put one under another (up to three levels) and give it an image; a category page shows what its subcategories hold. **Media** keeps your images.
- Fill in images, description, weight and dimensions (shipping quotes use them), and NCM and GTIN
  if your invoices need them.

### From a Spreadsheet

Connect an AI under **AI / MCP** and ask it to import your file. It shows a preview, you confirm,
and new products arrive as drafts. **Imports** lists every run and can undo it. See
[Importing Spreadsheets](./AI_MCP_GUIDE.md#importing-spreadsheets).

### Price on request

Tick **Price on request** in the product form to hide the price. The product cannot be bought
online; the button sends the customer to the **Link to ask for prices**, in **Settings**. It can be:

- WhatsApp: `https://wa.me/5511999999999` (country and area code, digits only).
- E-mail: `mailto:loja@exemplo.com.br`. The message opens with the product name and link filled in.
- Your chat or contact page: `https://your-store.com/contact`.

The link accepts `https://`, `http://`, `mailto:` and `tel:`, up to 500 characters. The store
replaces `{product}` with the product name, `{url}` with the product page address and `{slug}` with
its identifier, for example `https://your-store.com/contact?item={product}`. Web links open in a
new tab. Stores that had a WhatsApp number keep working: it became a `https://wa.me/...` link.

### Coupons for part of the store

In **Coupons**, choose **Applies to**: the whole store, specific products, products with a tag, or
categories. For example, 20% off everything tagged `retro`, or R$ 10 off the Super Nintendo
category. Only the matching items in the bag are discounted, and the minimum order counts only those
items. If nothing in the bag matches, the customer sees that the coupon does not apply. Products with
price on request or sold only by subscription are never discounted. Coupons you already have keep
applying to the whole store.

### First purchase and uses per customer

In **Coupons**, turn on **First purchase only** for a welcome coupon: it works for a customer who has no paid order yet. **Uses per customer** limits how many orders of the same customer can use a coupon (empty means no limit). Canceled orders do not count. Signed-in customers are recognized by their account; others by the e-mail typed at checkout. The coupon is checked when the order is placed, so the cart accepts it and a customer who does not qualify sees a clear message at checkout. People can use several e-mail addresses, so this reduces abuse but does not stop someone determined.

### Coupon links

Add `?cupom=CODE` to any store address, for example `https://your-store.com/?cupom=WELCOME10`. The
coupon is applied when the customer adds a product. With a minimum order, it waits until the cart
reaches it.

## Orders

1. A new order waits for payment. Payment plugins confirm it; otherwise change the status yourself.
2. Pack it and add a **shipment** with carrier and tracking code. The customer sees it in their
   account.
3. Answer questions under **Messages**.

### Invoices (NF-e)

The store does not issue invoices: your ERP does. To connect one, install its plugin and approve the
access to invoice data, which includes the customer's CPF or CNPJ, then turn on **Settings → Checkout
→ Ask for CPF/CNPJ at every checkout**. Name the ERP in your privacy policy. The invoice shows on the
order in the Admin and on the customer's order page, and the customer gets an e-mail when it is
authorized. You can also record or correct one by hand on the order. When a customer deletes the
account, the DANFE and XML links are removed; number and key stay as tax records.

### Reviews

Open **Reviews** and turn on **Accept customer reviews** (it starts off). Only a signed-in customer
who received the product can review it (a digital product only has to be paid), once, with 1 to 5 stars, a text and up to 3 photos. Nothing
shows in the store until you approve it. The menu shows how many are waiting.

- **Approve** shows it on the product page; **Reject** hides it; **Delete** removes it and its photos.
- **Reply** writes a public answer under the review (visible once it is approved).
- When a customer edits a review it goes back to **Pending**.
- Deleting or anonymizing a customer also deletes their reviews and photos.
- Turning the setting off hides all reviews and stops new ones. Your approved reviews stay saved.
- The bundled storefront shows the stars on product cards and pages, the review list with photos and your reply, and the write form for customers who bought the product. Nothing of this shows while the setting is off.
- Customer text and photos are untrusted. Look at the photos before approving.

### Returns and Refunds

The customer asks for a return from the order page, or you open one. Approve or reject it, mark it
received and choose whether the items go back to stock. Then record the **refund**: `manual` when
you send the money yourself, `gateway` when the payment plugin supports it. Only admins refund.

## Customers and Privacy

Customers can download their data and delete their account on their own. Admins can do both for
them from the customer page. Deleting anonymizes orders and keeps them for tax records. It cannot be
undone.

## Sign in with Google

In the Admin, open **Social login** to let customers sign in with their Google account. Create an
"OAuth client ID" (type Web application) in the Google Cloud Console, paste the Client ID and
Client Secret here, copy the redirect URI shown on the page into the Google console, and turn it on.
The secret is saved encrypted and is never shown again. Until it is on and complete, no Google
button appears and customers keep signing in as before. The bundled storefront shows the button on its own; a custom theme must show it too, see
the storefront guide. If the Google e-mail belongs to a customer who already has an account, the
two are joined, but only when Google confirms that e-mail.

## Your Team

**Team** adds people with their own e-mail and password. Do not share one account.

| | Admin | Operator |
| :--- | :--- | :--- |
| Catalog, media, collections, coupons | Yes | Yes |
| Orders, shipments, returns, messages, customers | Yes | Yes |
| Preview imports | Yes | Yes |
| Apply or undo imports, refunds, customer data export and deletion | Yes | No |
| Plugins, theme, store settings, legal pages, e-mail, updates | Yes | No |
| AI tokens, webhooks, audit log, team | Yes | No |

Operators can still view some of these through the API, but cannot change them. Give a new person an
initial password and ask them to change it under **Security & e-mail → My password**. Blocking
someone or changing their role or password signs them out at once.

AI tokens are not tied to the person who created them. Review the list under **AI / MCP** when
someone leaves.

## Working With an AI

Create one token per assistant, with only the scopes it needs, and revoke what you no longer use.
Useful requests:

- *"Check my catalog and tell me what is missing."*
- *"Raise the price of every mug by 5%. Show me the preview first."*
- *"Which orders are paid and not shipped?"*
- *"Draft answers to the open customer messages. Do not send before I read them."*

The **Audit Log** shows what each token changed.

## Backups and Updates

Back up the database, the storage folder and `.env`, and test a restore. Read the changelog before
updating. Commands are in [Updating & Backups](./DEPLOY_GUIDE.md#_6-updating-backups).

## When Something Goes Wrong

| Problem | What to do |
| :--- | :--- |
| No sign-in code arrives | Issue one on the server: see [When e-mail is down](./DEPLOY_GUIDE.md#when-e-mail-is-down). |
| Forgot your password | Use **Forgot password** on the sign-in page. |
| An integration stopped | Open the plugin page and read its recent jobs. |
| A product is missing from the store | Check that it is active, not a draft. |
