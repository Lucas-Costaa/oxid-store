import { ref } from 'vue'
import { notify } from './ui'

const CART_ID_KEY = 'oxidstore_cart_id'
const PENDING_COUPON_KEY = 'oxidstore_pending_coupon'
const CUSTOMER_TOKEN_KEY = 'oxidstore_customer_token'

export interface CollectionDto {
  id: string
  name: string
  slug: string
  description: string | null
  position: number
  parent_id: string | null
  image_url: string | null
}

export interface ManufacturerDto {
  id: string
  name: string
  slug: string
  logo_url: string | null
  website: string | null
}

export interface VariantDto {
  id: string
  product_id: string
  sku: string
  title: string
  price_cents: number
  compare_at_price_cents?: number | null
  gtin?: string | null
  stock_quantity: number
  reserved_quantity: number
  available_stock: number
  weight_grams?: number
  image_url: string | null
  attributes: Record<string, unknown>
}

export interface ProductImage {
  id: string
  product_id: string
  url: string
  position: number
}

export interface ProductDetail {
  product_type?: 'physical' | 'digital' | 'affiliate'
  affiliate_url?: string | null
  subscription_only?: boolean
  price_on_request?: boolean
  /** Average of the approved reviews (two decimals); null without any, or while reviews are off. */
  avg_rating?: number | null
  review_count?: number
  id: string
  title: string
  slug: string
  description: string | null
  brand?: string | null
  manufacturer_id?: string | null
  manufacturer?: ManufacturerDto | null
  status: string
  metadata: Record<string, unknown>
  seo_title?: string | null
  seo_description?: string | null
  tags?: { name: string; slug: string }[]
  collections?: CollectionDto[]
  variants: VariantDto[]
  images: ProductImage[]
}

export interface Paginated<T> {
  items: T[]
  page: number
  per_page: number
  total: number
}

export interface CartItemView {
  id: string
  variant_id: string
  product_id: string
  product_title: string
  product_slug: string
  sku: string
  variant_title: string
  quantity: number
  unit_price_cents: number
  line_total_cents: number
  available_stock: number
  weight_grams?: number
  image_url?: string | null
  is_digital?: boolean
  requires_shipping?: boolean
  is_affiliate?: boolean
}

export interface CartView {
  id: string
  customer_id: string | null
  currency: string
  items: CartItemView[]
  items_count: number
  subtotal_cents: number
  discount_code?: string | null
  discount_cents?: number
  /** The coupon is for a first purchase only; for a guest it is checked at checkout. */
  discount_first_order_only?: boolean
  discount_max_uses_per_customer?: number | null
  total_cents?: number
}

export interface MarketingOptIn {
  opted_in: boolean
  origin: 'signup' | 'checkout' | 'account' | null
  changed_at: string | null
}

export interface PublicUser {
  id: string
  email: string
  name: string
  document?: string | null
  phone?: string | null
  role: string
}

export interface AuthResponse {
  token: string
  user: PublicUser
}

export interface PaymentMethod {
  slug: string
  name: string
  is_native: boolean
  /** The ways to pay this plugin offers (`pix`, `boleto`, `credit_card`); empty when it has one. */
  methods?: string[]
  /** The checkout asks for the payer's name and CPF or CNPJ. */
  requires_document?: boolean
  /** The checkout shows a card form when the customer picks `credit_card`. */
  card_form?: boolean
  /** The card fields come from this gateway's script, opened with its public key. */
  card_token_form?: { provider: 'mercadopago'; public_key: string }
  supports_installments?: boolean
}

/** One-time token made by the gateway's own card fields. */
export interface GatewayCard {
  token: string
  brand: string
}

/** Card typed in the checkout. Sent to the server once and never kept. */
export interface CardInput {
  holder_name: string
  number: string
  expiry_month: string
  expiry_year: string
  cvv: string
  /** The card holder's address, asked when the order has no delivery address. */
  billing_zip?: string
  billing_number?: string
  billing_phone?: string
}

export interface ShippingRate {
  service_code: string
  service_name: string
  price_cents: number
  estimated_days: number
}

export interface ShippingQuote {
  plugin_slug: string
  plugin_name: string
  rates: ShippingRate[]
  /** Set when the carrier failed: a generic text to show the shopper. */
  message?: string
}

export interface AddressLookup {
  zip: string
  street: string
  complement: string
  neighborhood: string
  city: string
  state: string
}

export interface AddressInput {
  label: string | null
  recipient_name: string
  phone: string | null
  zip: string
  street: string
  number: string | null
  complement: string | null
  neighborhood: string | null
  city: string
  state: string
  is_default: boolean
}

export interface CustomerAddress extends AddressInput {
  id: string
}

export interface OrderItem {
  id: string
  variant_id: string
  sku_snapshot: string
  title_snapshot: string
  quantity: number
  unit_price_cents: number
  /** Absent when the product is no longer on sale or has no photo. */
  product_slug?: string | null
  image_url?: string | null
}

export interface LicenseKeyView {
  id: string
  product_id: string
  product_title: string
  order_item_id: string | null
  key: string
  assigned_at: string | null
  revoked: boolean
}

export interface OrderInvoice {
  status: 'authorized' | 'canceled'
  number: string | null
  series: string | null
  access_key: string | null
  danfe_url: string | null
  xml_url: string | null
}

export interface OrderDetail {
  customer_name?: string | null
  customer_document?: string | null
  id: string
  order_number: string
  customer_id: string | null
  status: string
  subtotal_cents: number
  shipping_cents: number
  discount_cents: number
  total_cents: number
  /** Card installments chosen (1 = in full) and the fee they added, already inside `total_cents`. */
  installments?: number
  installment_fee_cents?: number
  payment_plugin_id: string | null
  payment_external_id: string | null
  payment_payload: Record<string, unknown>
  items: OrderItem[]
  license_keys?: LicenseKeyView[]
  /** Set once an ERP recorded an authorized or canceled invoice. */
  invoice?: OrderInvoice | null
  reservation_expires_at?: string | null
  shipping_address: Record<string, unknown>
  unread_from_staff: number
  created_at: string
}

export interface OrderMessage {
  id: string
  from_staff: boolean
  body: string
  created_at: string
}

export interface StoreSettings {
  store_name: string
  store_description: string | null
  support_email: string | null
  default_locale: string
  default_currency: string
  accepted_currencies: string[]
  country_code: string
  timezone: string
  weight_unit: string
  dimension_unit: string
  shipping_origin_zip?: string | null
  show_cookie_notice?: boolean
  customer_messages_enabled?: boolean
  require_customer_document?: boolean
  whatsapp_number?: string | null
  price_request_url?: string | null
  customer_login_mode?: string
  /** Customers who bought a product may review it. Off: the reviews routes answer 404. */
  reviews_enabled?: boolean
  /** Sign-in providers on and complete (`google`). Empty or missing: no social button. */
  social_logins?: string[]
  tracking_scripts?: import('./privacy').TrackingScript[]
}

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message)
  }
}

export const cart = ref<CartView | null>(null)
export const customer = ref<PublicUser | null>(null)
export const storeSettings = ref<StoreSettings | null>(null)
export const collections = ref<CollectionDto[]>([])

/** The categories right under `parent`; `null` gives the top ones. */
export const childCollections = (parent: string | null) =>
  collections.value.filter((c) => (c.parent_id ?? null) === parent)

/** From the top category down to the one above `col`. */
export function collectionPath(col: CollectionDto): CollectionDto[] {
  const path: CollectionDto[] = []
  let parent = col.parent_id
  while (parent && path.length < 3) {
    const node = collections.value.find((c) => c.id === parent)
    if (!node) break
    path.unshift(node)
    parent = node.parent_id
  }
  return path
}
export const manufacturers = ref<ManufacturerDto[]>([])
/** A coupon from a shared link (`?cupom=CODE`) waiting for items in the cart. */
export const pendingCoupon = ref<string | null>(localStorage.getItem(PENDING_COUPON_KEY))

function setPendingCoupon(code: string | null) {
  pendingCoupon.value = code
  if (code) localStorage.setItem(PENDING_COUPON_KEY, code)
  else localStorage.removeItem(PENDING_COUPON_KEY)
}

export function formatCents(cents: number): string {
  const locale = storeSettings.value?.default_locale || 'pt-BR'
  const currency = storeSettings.value?.default_currency || 'BRL'
  return (cents / 100).toLocaleString(locale, {
    style: 'currency',
    currency,
  })
}

export function formatDate(iso: string): string {
  const locale = storeSettings.value?.default_locale || 'pt-BR'
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleDateString(locale, {
    day: '2-digit',
    month: 'short',
    year: 'numeric',
  })
}

export function statusMeta(status: string): { label: string; tone: string } {
  const map: Record<string, { label: string; tone: string }> = {
    canceled: { label: 'Cancelado', tone: 'bg-stone-100 text-stone-600 border-stone-200' },
    paid: { label: 'Pago', tone: 'bg-emerald-50 text-emerald-800 border-emerald-200' },
    pending_payment: {
      label: 'Aguardando pagamento',
      tone: 'bg-amber-50 text-amber-800 border-amber-200',
    },
    processing: { label: 'Em preparo', tone: 'bg-sky-50 text-sky-800 border-sky-200' },
    shipped: { label: 'Enviado', tone: 'bg-indigo-50 text-indigo-800 border-indigo-200' },
    delivered: { label: 'Entregue', tone: 'bg-emerald-50 text-emerald-800 border-emerald-200' },
    returned: { label: 'Devolvido', tone: 'bg-stone-100 text-stone-700 border-stone-200' },
    refunded: { label: 'Reembolsado', tone: 'bg-red-50 text-red-700 border-red-200' },
  }
  return map[status] ?? { label: status, tone: 'bg-stone-100 text-stone-700 border-stone-200' }
}

export function resolveMediaUrl(url: string | null | undefined): string {
  if (!url) return ''
  return url
}

export function getCustomerToken(): string | null {
  return localStorage.getItem(CUSTOMER_TOKEN_KEY)
}

/** Messages the core sends for coupon rules the buyer can hit, shown in Portuguese. */
const KNOWN_MESSAGES: Record<string, string> = {
  'this coupon is only for a first purchase': 'Este cupom é válido apenas na primeira compra.',
  'you already used this coupon': 'Você já usou este cupom.',
  'enter your e-mail to use this coupon': 'Informe seu e-mail para usar este cupom.',
  'this coupon does not apply to the items in your bag': 'Este cupom não vale para os itens do carrinho.',
  'coupon is inactive': 'Este cupom não está ativo.',
  'coupon has expired': 'Este cupom expirou.',
  'coupon is not valid yet': 'Este cupom ainda não começou a valer.',
  'coupon usage limit reached': 'Este cupom atingiu o limite de usos.',
}

export async function api<T>(path: string, options: RequestInit = {}): Promise<T> {
  const token = getCustomerToken()
  const headers = new Headers(options.headers || {})
  if (token) headers.set('Authorization', `Bearer ${token}`)
  if (options.body && !(options.body instanceof FormData) && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }

  const res = await fetch(path, { ...options, headers })
  if (!res.ok) {
    let msg = `Erro HTTP ${res.status}`
    try {
      const err = await res.json()
      msg = err.description || err.error || msg
    } catch {
      // ignore non-JSON error
    }
    const minimum = /minimum order amount not reached \((\d+) cents required\)/.exec(msg)
    if (minimum) {
      throw new ApiError(`O pedido mínimo para este cupom é ${formatCents(Number(minimum[1]))}.`, res.status)
    }
    throw new ApiError(KNOWN_MESSAGES[msg] ?? msg, res.status)
  }

  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}

export function listProducts(params: {
  search?: string
  collection?: string
  manufacturer?: string
  tag?: string
  page?: number
  perPage?: number
} = {}): Promise<Paginated<ProductDetail>> {
  const qs = new URLSearchParams()
  if (params.search?.trim()) qs.set('search', params.search.trim())
  if (params.collection?.trim()) qs.set('collection', params.collection.trim())
  if (params.manufacturer?.trim()) qs.set('manufacturer', params.manufacturer.trim())
  if (params.tag?.trim()) qs.set('tag', params.tag.trim())
  qs.set('page', String(params.page ?? 1))
  qs.set('per_page', String(params.perPage ?? 24))
  return api<Paginated<ProductDetail>>(`/api/v1/storefront/products?${qs}`)
}

export function getProduct(slug: string, preview?: string): Promise<ProductDetail> {
  const qs = preview ? `?preview=${encodeURIComponent(preview)}` : ''
  return api<ProductDetail>(`/api/v1/storefront/products/${encodeURIComponent(slug)}${qs}`)
}

let collectionsPromise: Promise<CollectionDto[]> | null = null
export function loadCollections(force = false): Promise<CollectionDto[]> {
  if (!force && collectionsPromise) return collectionsPromise
  collectionsPromise = api<CollectionDto[]>('/api/v1/storefront/collections')
    .then((list) => {
      collections.value = list
      return list
    })
    .catch(() => {
      collectionsPromise = null
      return collections.value
    })
  return collectionsPromise
}

let manufacturersPromise: Promise<ManufacturerDto[]> | null = null
export function loadManufacturers(force = false): Promise<ManufacturerDto[]> {
  if (!force && manufacturersPromise) return manufacturersPromise
  manufacturersPromise = api<ManufacturerDto[]>('/api/v1/storefront/manufacturers')
    .then((list) => {
      manufacturers.value = list
      return list
    })
    .catch(() => {
      manufacturersPromise = null
      return manufacturers.value
    })
  return manufacturersPromise
}

let settingsPromise: Promise<void> | null = null
export function loadSettings(): Promise<void> {
  settingsPromise ??= api<StoreSettings>('/api/v1/storefront/settings')
    .then((settings) => {
      storeSettings.value = settings
      if (settings.store_name) {
        document.title = `${settings.store_name} · Loja`
      }
    })
    .catch(() => {
      settingsPromise = null
    })
  return settingsPromise
}

let cartPromise: Promise<CartView> | null = null
export function ensureCart(): Promise<CartView> {
  cartPromise ??= loadOrCreateCart().finally(() => {
    cartPromise = null
  })
  return cartPromise
}

async function loadOrCreateCart(): Promise<CartView> {
  const savedId = localStorage.getItem(CART_ID_KEY)
  if (savedId) {
    try {
      const existing = await api<CartView>(`/api/v1/storefront/carts/${savedId}`)
      cart.value = existing
      return applyPendingCoupon(existing)
    } catch (err) {
      if (!(err instanceof ApiError) || err.status !== 404) throw err
      localStorage.removeItem(CART_ID_KEY)
    }
  }

  await loadSettings()
  const currency = storeSettings.value?.default_currency || 'BRL'
  const created = await api<CartView>('/api/v1/storefront/carts', {
    method: 'POST',
    body: JSON.stringify({ currency }),
  })
  localStorage.setItem(CART_ID_KEY, created.id)
  cart.value = created
  return created
}

export async function addToCart(variantId: string, quantity = 1): Promise<CartView> {
  const c = await ensureCart()
  const updated = await api<CartView>(`/api/v1/storefront/carts/${c.id}/items`, {
    method: 'POST',
    body: JSON.stringify({ variant_id: variantId, quantity }),
  })
  cart.value = updated
  return applyPendingCoupon(updated)
}

export async function updateCartItemQty(itemId: string, quantity: number): Promise<CartView> {
  const c = await ensureCart()
  const updated = await api<CartView>(`/api/v1/storefront/carts/${c.id}/items/${itemId}`, {
    method: 'PATCH',
    body: JSON.stringify({ quantity }),
  })
  cart.value = updated
  return applyPendingCoupon(updated)
}

export async function removeCartItem(itemId: string): Promise<CartView> {
  const c = await ensureCart()
  const updated = await api<CartView>(`/api/v1/storefront/carts/${c.id}/items/${itemId}`, {
    method: 'DELETE',
  })
  cart.value = updated
  return updated
}

/** Keeps the coupon of a shared link (`?cupom=CODE`) until the cart can use it. */
function captureCouponFromUrl() {
  const params = new URLSearchParams(window.location.search)
  const code = (params.get('cupom') ?? params.get('coupon'))?.trim().toUpperCase()
  if (!code) return
  setPendingCoupon(code)
  notify(`Cupom ${code} será aplicado no carrinho`, 'success')
}

/** Never fails: a coupon problem must not break the cart action that triggered it. */
async function applyPendingCoupon(current: CartView): Promise<CartView> {
  const code = pendingCoupon.value
  if (!code || current.items.length === 0) return current
  try {
    const updated = await api<CartView>(`/api/v1/storefront/carts/${current.id}/coupon`, {
      method: 'POST',
      body: JSON.stringify({ code }),
    })
    setPendingCoupon(null)
    cart.value = updated
    notify(`Cupom ${code} aplicado`, 'success')
    return updated
  } catch (err) {
    // Below the minimum order it stays pending; an invalid or expired code is dropped.
    if (err instanceof ApiError && err.status === 400 && !err.message.includes('pedido mínimo')) {
      setPendingCoupon(null)
      notify(`O cupom ${code} não é válido`)
    }
    return current
  }
}

export async function applyCoupon(code: string): Promise<CartView> {
  const c = await ensureCart()
  const updated = await api<CartView>(`/api/v1/storefront/carts/${c.id}/coupon`, {
    method: 'POST',
    body: JSON.stringify({ code: code.trim() }),
  })
  cart.value = updated
  return updated
}

export async function removeCoupon(): Promise<CartView> {
  setPendingCoupon(null)
  const c = await ensureCart()
  const updated = await api<CartView>(`/api/v1/storefront/carts/${c.id}/coupon`, {
    method: 'DELETE',
  })
  cart.value = updated
  return updated
}

export async function quoteShipping(
  destZip: string,
  items: { sku: string; quantity: number; weight_grams?: number }[],
): Promise<ShippingQuote[]> {
  return api<ShippingQuote[]>('/api/v1/storefront/shipping/rates', {
    method: 'POST',
    body: JSON.stringify({
      dest_zip: destZip,
      items: items.map((i) => ({
        sku: i.sku,
        quantity: i.quantity,
        weight_grams: i.weight_grams ?? 300,
      })),
    }),
  })
}

export async function refreshCustomer() {
  if (!getCustomerToken()) {
    customer.value = null
    return
  }
  try {
    customer.value = await api<PublicUser>('/api/v1/storefront/auth/me')
  } catch {
    localStorage.removeItem(CUSTOMER_TOKEN_KEY)
    customer.value = null
  }
}

export async function saveCustomerAuth(res: AuthResponse) {
  localStorage.setItem(CUSTOMER_TOKEN_KEY, res.token)
  customer.value = res.user
  await claimCart()
}

/**
 * Ties the saved cart to the signed-in customer. A cart that belongs to another account (a shared
 * browser, or a second account) cannot be ordered with this one: its items move to a new cart.
 */
async function claimCart() {
  const savedCartId = localStorage.getItem(CART_ID_KEY)
  if (!savedCartId || !customer.value) return
  try {
    cart.value = await api<CartView>(`/api/v1/storefront/carts/${savedCartId}/attach`, {
      method: 'POST',
    })
  } catch (err) {
    if (!(err instanceof ApiError) || (err.status !== 401 && err.status !== 404)) return
    let items: CartView['items'] = []
    try {
      items = (await api<CartView>(`/api/v1/storefront/carts/${savedCartId}`)).items
    } catch {
      // the old cart is gone: there is nothing to copy
    }
    localStorage.removeItem(CART_ID_KEY)
    cart.value = null
    await ensureCart()
    for (const item of items) {
      await addToCart(item.variant_id, item.quantity).catch(() => {})
    }
  }
}

export function logoutCustomer() {
  localStorage.removeItem(CUSTOMER_TOKEN_KEY)
  customer.value = null
  // The cart belongs to the account that just left: whoever comes next starts an empty one.
  localStorage.removeItem(CART_ID_KEY)
  cart.value = null
}

/* ---------- Conta do cliente ---------- */

const ACCOUNT = '/api/v1/storefront/account'

export async function updateProfile(input: { name: string; document?: string; phone?: string }) {
  customer.value = await api<PublicUser>(`${ACCOUNT}/profile`, {
    method: 'PATCH',
    body: JSON.stringify(input),
  })
}

/** O servidor invalida os tokens antigos: guarda o novo para manter a sessão. */
export async function changePassword(currentPassword: string, newPassword: string) {
  const res = await api<AuthResponse>(`${ACCOUNT}/password`, {
    method: 'POST',
    body: JSON.stringify({ current_password: currentPassword, new_password: newPassword }),
  })
  localStorage.setItem(CUSTOMER_TOKEN_KEY, res.token)
  customer.value = res.user
}

export function listAddresses() {
  return api<CustomerAddress[]>(`${ACCOUNT}/addresses`)
}

export function saveAddress(input: AddressInput, id?: string) {
  return api<CustomerAddress>(id ? `${ACCOUNT}/addresses/${id}` : `${ACCOUNT}/addresses`, {
    method: id ? 'PUT' : 'POST',
    body: JSON.stringify(input),
  })
}

export function setDefaultAddress(id: string) {
  return api<CustomerAddress>(`${ACCOUNT}/addresses/${id}/default`, { method: 'POST' })
}

export function deleteAddress(id: string) {
  return api<void>(`${ACCOUNT}/addresses/${id}`, { method: 'DELETE' })
}

export function lookupZip(zip: string) {
  return api<AddressLookup>(`/api/v1/storefront/address/${zip}`)
}

/* ---------- Pedidos ---------- */

const ORDERS = '/api/v1/storefront/orders'

export function getOrder(id: string) {
  return api<OrderDetail>(`${ORDERS}/${id}`)
}

export interface PayInput {
  card?: CardInput
  gateway_card?: GatewayCard
  /** Subscriptions: charge the renewals to this card. */
  save_card?: boolean
  payment_method?: string
  customer_name?: string
  customer_document?: string
}

export function orderAction(id: string, action: 'pay' | 'cancel' | 'received', input?: PayInput) {
  return api<OrderDetail>(`${ORDERS}/${id}/${action}`, {
    method: 'POST',
    ...(input ? { body: JSON.stringify(input) } : {}),
  })
}

export function listOrderMessages(id: string) {
  return api<OrderMessage[]>(`${ORDERS}/${id}/messages`)
}

export function sendOrderMessage(id: string, body: string) {
  return api<OrderMessage>(`${ORDERS}/${id}/messages`, {
    method: 'POST',
    body: JSON.stringify({ body }),
  })
}

export function simulatePixPayment(externalId: string) {
  return api('/api/v1/webhooks/plugins/pix-mock', {
    method: 'POST',
    body: JSON.stringify({ external_id: externalId, event: 'payment.paid' }),
  })
}

export async function initStorefront() {
  captureCouponFromUrl()
  await Promise.all([loadSettings(), loadCollections(), loadManufacturers(), refreshCustomer()])
  const savedCartId = localStorage.getItem(CART_ID_KEY)
  if (savedCartId) {
    await claimCart().catch(() => {})
    await ensureCart().catch(() => {})
  }
}

/* ---------- Product helpers ---------- */

export function cheapestVariant(product: ProductDetail): VariantDto | null {
  if (!product.variants.length) return null
  const inStock = product.variants.filter((v) => v.available_stock > 0)
  const pool = inStock.length ? inStock : product.variants
  return [...pool].sort((a, b) => a.price_cents - b.price_cents)[0] ?? null
}

export function compareProductPrices(a: ProductDetail, b: ProductDetail, descending: boolean): number {
  if (a.product_type === 'affiliate') return b.product_type === 'affiliate' ? 0 : 1
  if (b.product_type === 'affiliate') return -1
  const difference = (cheapestVariant(a)?.price_cents ?? 0) - (cheapestVariant(b)?.price_cents ?? 0)
  return descending ? -difference : difference
}

const WHATSAPP_LINK = /^https?:\/\/(wa\.me|api\.whatsapp\.com)\//i
const PRICE_LINK_SCHEMES = /^(https?:\/\/|mailto:|tel:)/i

/** True when the link opens a WhatsApp chat. */
export function isWhatsAppLink(href: string): boolean {
  return WHATSAPP_LINK.test(href)
}

/** True for http(s) links, which open in a new tab; mailto: and tel: open in place. */
export function isWebLink(href: string): boolean {
  return /^https?:\/\//i.test(href)
}

/**
 * Where a shopper goes to ask the price of a product; null when the store has no link.
 * Uses `price_request_url` (placeholders {product}, {url}, {slug}); a mailto: link without a
 * subject and a wa.me link without a text get them filled in. Without `price_request_url`, the
 * old `whatsapp_number` still builds a WhatsApp chat.
 */
export function priceRequestLink(product: { title: string; slug: string }): string | null {
  const pageUrl = `${window.location.origin}/p/${product.slug}`
  const text = `Olá! Quero saber o preço de ${product.title}: ${pageUrl}`
  const configured = storeSettings.value?.price_request_url?.trim()
  if (!configured) {
    const number = storeSettings.value?.whatsapp_number
    if (!number) return null
    return `https://wa.me/${number}?text=${encodeURIComponent(text)}`
  }
  if (!PRICE_LINK_SCHEMES.test(configured)) return null
  const values: Record<string, string> = { product: product.title, url: pageUrl, slug: product.slug }
  const link = configured.replace(/\{(product|url|slug)\}/g, (_, key: string) =>
    encodeURIComponent(values[key]),
  )
  const joiner = link.includes('?') ? '&' : '?'
  if (/^mailto:/i.test(link)) {
    const extra: string[] = []
    if (!/[?&]subject=/i.test(link)) extra.push(`subject=${encodeURIComponent(`Preço de ${product.title}`)}`)
    if (!/[?&]body=/i.test(link)) extra.push(`body=${encodeURIComponent(text)}`)
    return extra.length ? `${link}${joiner}${extra.join('&')}` : link
  }
  if (WHATSAPP_LINK.test(link) && !/[?&]text=/i.test(link)) {
    return `${link}${joiner}text=${encodeURIComponent(text)}`
  }
  return link
}

export function totalStock(product: ProductDetail): number {
  return product.variants.reduce((acc, v) => acc + v.available_stock, 0)
}

export function isSoldOut(product: ProductDetail): boolean {
  return totalStock(product) <= 0
}

export function onSale(variant: VariantDto | null | undefined): boolean {
  return Boolean(
    variant?.compare_at_price_cents && variant.compare_at_price_cents > variant.price_cents,
  )
}

export function discountPercent(variant: VariantDto | null | undefined): number {
  if (!variant?.compare_at_price_cents || variant.compare_at_price_cents <= variant.price_cents) {
    return 0
  }
  return Math.round(
    ((variant.compare_at_price_cents - variant.price_cents) / variant.compare_at_price_cents) * 100,
  )
}

export function coverImage(product: ProductDetail): string {
  return resolveMediaUrl(
    product.images[0]?.url || product.variants.find((v) => v.image_url)?.image_url || '',
  )
}

export function secondaryImage(product: ProductDetail): string {
  const first = coverImage(product)
  const candidate =
    product.images.find((i) => i.url && i.url !== first)?.url ||
    product.variants.find((v) => v.image_url && v.image_url !== first)?.image_url ||
    ''
  return resolveMediaUrl(candidate)
}

const SWATCH_MAP: [RegExp, string][] = [
  [/black|preto|obsidian|onyx|grafite|charcoal/i, '#1C1917'],
  [/white|branco|off-white|cream|creme|washi|marfim/i, '#F5F5F4'],
  [/red|vermelh|coral|terracota|carmim|vermilion/i, '#DC2626'],
  [/blue|azul|navy|marinho|soda|cobalt/i, '#2563EB'],
  [/green|verde|olive|oliva|sage|mint|menta/i, '#15803D'],
  [/yellow|amarel|yuja|gold|dourado|ochre/i, '#EAB308'],
  [/pink|rosa|blush|magenta/i, '#EC4899'],
  [/purple|roxo|lilac|uva|grape|violet/i, '#7C3AED'],
  [/orange|laranja|amber|âmbar/i, '#EA580C'],
  [/gray|grey|cinza|stone|pedra|prata|silver/i, '#78716C'],
  [/brown|marrom|sand|areia|bege|beige|camel/i, '#A16207'],
]

export function swatchColor(variant: VariantDto): string | null {
  const raw = `${String(variant.attributes?.color ?? '')} ${variant.title}`
  return SWATCH_MAP.find(([re]) => re.test(raw))?.[1] ?? null
}

export function cartTotalCents(c: CartView | null): number {
  if (!c) return 0
  if (typeof c.total_cents === 'number') return c.total_cents
  return Math.max(0, c.subtotal_cents - (c.discount_cents ?? 0))
}

/** One way to pay by card, worked out by the server. */
export interface InstallmentOption {
  installments: number
  fee_percent: number
  fee_cents: number
  /** Order total plus the fee: what is charged. */
  total_cents: number
  installment_cents: number
  last_installment_cents: number
  interest_free: boolean
}

/** The installment options for an amount. Only for showing: the server works them out again at checkout. */
export function quoteInstallments(totalCents: number): Promise<InstallmentOption[]> {
  return api<InstallmentOption[]>(`/api/v1/storefront/installments?total_cents=${Math.round(totalCents)}`)
}

/** The label of an option: "1x de R$ 100,00", "3x de R$ 33,33 sem juros" or "6x de R$ 18,00 (total R$ 108,00)". */
export function installmentLabel(option: InstallmentOption): string {
  const each = formatCents(option.installment_cents)
  if (option.installments === 1) return `1x de ${each}`
  if (option.interest_free) return `${option.installments}x de ${each} sem juros`
  return `${option.installments}x de ${each} (total ${formatCents(option.total_cents)})`
}

/**
 * The line for a product page: the best interest-free option ("ou em até 10x de R$ 12,00 sem juros"),
 * or the longest plan with its total when none is free. Empty when the store offers only 1x.
 */
export function installmentHint(options: InstallmentOption[]): string {
  const plans = options.filter((o) => o.installments > 1)
  if (!plans.length) return ''
  const free = plans.filter((o) => o.interest_free)
  const best = (free.length ? free : plans).reduce((a, b) => (b.installments > a.installments ? b : a))
  const each = formatCents(best.installment_cents)
  return best.interest_free
    ? `ou em até ${best.installments}x de ${each} sem juros`
    : `ou em até ${best.installments}x de ${each} (total ${formatCents(best.total_cents)})`
}
