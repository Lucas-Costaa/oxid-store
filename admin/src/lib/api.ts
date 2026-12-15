import { computed, ref } from 'vue'
import { t } from './i18n'

const TOKEN_KEY = 'oxidstore_admin_token'

export interface PublicUser {
  id: string
  email: string
  name: string
  role: string
  is_active: boolean
  created_at: string
}

export interface AuthResponse {
  token: string
  token_type: string
  expires_in: number
  user: PublicUser
}

export type LoginResponse =
  | AuthResponse
  | {
      verification_required: true
      challenge_id: string
      expires_in: number
      email_sent: boolean
      code_in_log: boolean
    }

export interface SecurityStatus {
  code_mode: 'auto' | 'on' | 'off'
  code_required: boolean
  email_configured: boolean
  code_in_log: boolean
  production: boolean
}

export interface TrustedDevice {
  id: string
  label: string
  ip: string | null
  created_at: string
  last_used_at: string
  expires_at: string
}

export interface EmailSettings {
  enabled: boolean
  smtp_host: string | null
  smtp_port: number
  smtp_security: string
  smtp_username: string | null
  has_password: boolean
  from_email: string | null
  from_name: string | null
  order_emails: boolean
  plugin: string | null
  plugin_from_email: string | null
  plugin_from_name: string | null
  ready: boolean
}

export interface SocialLoginSettings {
  provider: string
  enabled: boolean
  client_id: string | null
  has_secret: boolean
  ready: boolean
  redirect_uri: string
}

// One remembered-device token per admin e-mail on this browser.
const deviceKey = (email: string) => `oxidstore_admin_device:${email.trim().toLowerCase()}`

export function getDeviceToken(email: string): string | null {
  return localStorage.getItem(deviceKey(email))
}

export function setDeviceToken(email: string, token: string) {
  localStorage.setItem(deviceKey(email), token)
}

export interface DashboardStats {
  total_products: number
  active_products: number
  total_orders: number
  pending_payment_orders: number
  paid_orders: number
  paid_revenue_cents: number
  low_stock_variants: number
}

export interface CollectionModel {
  id: string
  name: string
  slug: string
  description: string | null
  position: number
  created_at: string
  parent_id: string | null
  image_url: string | null
}

export interface ManufacturerModel {
  id: string
  name: string
  slug: string
  logo_url: string | null
  website: string | null
  external_id: string | null
  products_count: number
  created_at: string
  updated_at: string
}

export interface DiscountModel {
  id: string
  code: string
  name: string
  discount_type: 'percentage' | 'fixed_amount' | 'free_shipping'
  value: number
  min_order_cents: number
  max_uses: number | null
  uses_count: number
  starts_at: string | null
  ends_at: string | null
  is_active: boolean
  first_order_only: boolean
  max_uses_per_customer: number | null
  created_at: string
  scope: { kind: 'product' | 'tag' | 'collection'; target: string; label: string }[]
}

export interface VariantDto {
  id: string
  product_id: string
  sku: string
  title: string
  price_cents: number
  compare_at_price_cents: number | null
  cost_cents: number | null
  gtin: string | null
  external_id: string | null
  stock_quantity: number
  reserved_quantity: number
  available_stock: number
  weight_grams: number
  length_cm: number
  width_cm: number
  height_cm: number
  image_url: string | null
  attributes: Record<string, unknown>
}

export interface ProductImage {
  id: string
  product_id: string
  url: string
  position: number
}

export interface ProductFile {
  id: string
  file_name: string
  content_type: string
  size_bytes: number
  sha256: string
  created_at: string
}

export type LicenseMode = 'none' | 'generated' | 'list'

export interface LicenseKeyView {
  id: string
  product_id: string
  product_title: string
  order_item_id: string | null
  key: string
  assigned_at: string | null
  revoked: boolean
}

export interface LicensePoolSummary {
  product_id: string
  license_mode: LicenseMode
  available: number
  assigned: number
  revoked: number
  total: number
}

export interface AddLicenseKeysResult {
  added: number
  skipped: number
  summary: LicensePoolSummary
}

export interface ProductDetail {
  tags: { name: string; slug: string }[]
  id: string
  title: string
  slug: string
  description: string | null
  brand: string | null
  manufacturer_id: string | null
  manufacturer: ManufacturerModel | null
  ncm: string | null
  origin_code: string | null
  external_id: string | null
  seo_title: string | null
  seo_description: string | null
  status: 'draft' | 'active' | 'archived'
  product_type: 'physical' | 'digital' | 'affiliate'
  affiliate_url: string | null
  subscription_only: boolean
  price_on_request: boolean
  license_mode: LicenseMode
  metadata: Record<string, unknown>
  collection_ids: string[]
  collections: CollectionModel[]
  variants: VariantDto[]
  images: ProductImage[]
  created_at: string
  updated_at: string
}

export interface Paginated<T> {
  items: T[]
  page: number
  per_page: number
  total: number
}

export interface OrderItem {
  id: string
  order_id: string
  variant_id: string
  sku_snapshot: string
  title_snapshot: string
  quantity: number
  unit_price_cents: number
  unit_cost_cents: number | null
}

export interface OrderMessage {
  id: string
  from_staff: boolean
  needs_reply: boolean
  body: string
  created_at: string
}

export interface Conversation {
  order_id: string
  order_number: string
  order_status: string
  total_cents: number
  customer_name: string | null
  customer_email: string | null
  awaiting_reply: boolean
  last_message_at: string
  messages: OrderMessage[]
}

export interface ConversationPage {
  items: Conversation[]
  total: number
  awaiting_total: number
}

export interface OrderInvoice {
  status: 'pending' | 'authorized' | 'rejected' | 'canceled'
  number: string | null
  series: string | null
  access_key: string | null
  danfe_url: string | null
  xml_url: string | null
  updated_at: string
}

export interface OrderDetail {
  invoice?: OrderInvoice | null
  id: string
  order_number: string
  external_id: string | null
  customer_id: string | null
  status: string
  subtotal_cents: number
  shipping_cents: number
  discount_cents: number
  total_cents: number
  installments?: number
  installment_fee_cents?: number
  shipping_address: Record<string, unknown>
  payment_plugin_id: string | null
  payment_external_id: string | null
  payment_payload: Record<string, unknown>
  reservation_expires_at: string | null
  awaiting_reply: boolean
  items: OrderItem[]
  license_keys: LicenseKeyView[]
  created_at: string
  updated_at: string
}

export interface PluginConfigField {
  key: string
  label: string
  type: 'text' | 'password' | 'secret' | 'boolean' | 'number' | 'select'
  required?: boolean
  secret?: boolean
  default?: unknown
  options?: string[]
  description?: string
}

export interface PluginManifest {
  slug: string
  name: string
  version: string
  author: string
  description?: string
  category: string
  min_oxidstore_version?: string
  type: 'payment' | 'shipping' | 'storage' | 'address' | 'email' | 'ai' | 'integration' | 'event_hook'
  integration?: {
    events: string[]
    webhooks: boolean
    schedule_minutes?: number
    actions: string[]
    order_details: boolean
    invoice_data?: boolean
    oauth_callback?: boolean
  }
  capabilities?: {
    storage?: { max_kb: number }
    read?: string[]
    admin_panels?: { slot: string; title: string }[]
  }
  data_version?: number
  agents_md?: string
  permissions: string[]
  config_schema: PluginConfigField[]
  payment_methods?: string[]
  supports_installments?: boolean
}

export interface PluginDetail extends PluginView {
  wasm_size: number
  sha256: string
  required_exports: string[]
  missing_exports: string[]
}

export interface PluginTestResult {
  ok: boolean
  function: string
  duration_ms: number
  output: unknown
  error: string | null
}

export interface PluginInspection {
  manifest: PluginManifest
  wasm_size: number
  sha256: string
  required_exports: string[]
  missing_exports: string[]
  installed: { version: string; plugin_type: string; is_active: boolean } | null
  new_permissions: string[]
  will_deactivate: boolean
  change: 'new' | 'update' | 'downgrade' | 'reinstall' | 'conflict'
  data_change: { from: number; to: number } | null
  incompatible: string | null
}

export interface PluginVersion {
  version: string
  sha256: string
  installed_at: string
  is_current: boolean
  incompatible: string | null
}

export interface ThemeVersion extends PluginVersion {
  slug: string
  name: string
}

export interface PluginView {
  id: string
  slug: string
  name: string
  version: string
  plugin_type: string
  is_active: boolean
  manifest: PluginManifest
  config: Record<string, unknown>
  missing_config: string[]
  in_use: boolean
  created_at: string
  updated_at: string
}

export interface MediaAsset {
  id: string
  storage_provider: string
  storage_key: string
  url: string
  filename: string
  mime_type: string
  size_bytes: number
  alt_text: string | null
  created_at: string
}

export interface PaginatedMedia {
  active_provider: string
  items: MediaAsset[]
  page: number
  per_page: number
  total: number
}

export interface CustomerSummary {
  id: string
  name: string
  email: string
  document: string | null
  phone: string | null
  external_id: string | null
  is_active: boolean
  orders_count: number
  total_spent_cents: number
  created_at: string
}

export interface CustomerDetail extends CustomerSummary {
  marketing_opt_in: {
    opted_in: boolean
    origin: 'signup' | 'checkout' | 'account' | null
    changed_at: string | null
  }
  orders: OrderDetail[]
}

export interface UpdateCheckResult {
  current_version: string
  latest_version: string | null
  update_available: boolean
  release_url: string | null
  release_notes: string | null
  github_repo: string | null
  can_auto_update: boolean
  message: string | null
}

export interface ApiTokenView {
  id: string
  name: string
  token_prefix: string
  scopes: string[]
  last_used_at: string | null
  created_at: string
}

export interface CreatedApiToken {
  token: string
  meta: ApiTokenView
}

export interface WebhookSubscriptionView {
  id: string
  url: string
  events: string[]
  secret_prefix: string
  description: string | null
  is_active: boolean
  created_at: string
  updated_at: string
}

export interface CreatedWebhookSubscription {
  subscription: WebhookSubscriptionView
  signing_secret: string
}

export interface WebhookDeliveryView {
  id: string
  subscription_id: string
  event_id: string
  event_type: string
  status: 'pending' | 'processing' | 'retrying' | 'delivered' | 'failed'
  attempts: number
  max_attempts: number
  next_attempt_at: string
  response_status: number | null
  response_body: string | null
  last_error: string | null
  delivered_at: string | null
  created_at: string
  updated_at: string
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
  shipping_origin_zip: string | null
  allow_ai_crawlers: boolean
  merchant_feed_enabled: boolean
  show_cookie_notice: boolean
  customer_messages_enabled: boolean
  reviews_enabled: boolean
  require_customer_document: boolean
  whatsapp_number: string | null
  price_request_url: string | null
  customer_login_mode: string
  alert_digest_enabled: boolean
  installment_rules: InstallmentRule[]
  min_installment_cents: number
  min_installments_order_cents: number
  tracking_scripts: TrackingScript[]
  brand_color: string | null
  logo_url: string | null
  updated_at: string
}

export interface InstallmentRule {
  from: number
  to: number
  fee_percent: number
}

export interface EmailTemplate {
  key: string
  vars: string[]
  subject: string
  body: string
  default_subject: string
  default_body: string
  customized: boolean
  source: 'theme' | 'admin' | 'default'
  theme_file: string | null
  enabled: boolean
  can_switch: boolean
}

export interface EmailPreview {
  subject: string
  text: string
  html: string
}

export interface StorefrontThemeStatus {
  mode: 'custom' | 'default'
  path: string
  files_count: number
  total_bytes: number
  updated_at: string | null
  theme: { slug: string; name: string; version: string; description?: string } | null
  previous_version: string | null
  change: 'new' | 'update' | 'downgrade' | 'reinstall' | null
}

export interface AuditLogEntry {
  id: string
  actor_type: 'admin_user' | 'api_token' | 'customer' | 'system' | 'plugin' | string
  actor_id: string | null
  actor_label: string
  action: string
  entity_type: string
  entity_id: string
  changes: Record<string, unknown>
  ip: string | null
  created_at: string
}

export interface StockHistoryEntry {
  id: string
  variant_id: string
  product_id: string | null
  sku: string | null
  reason: string
  delta: number
  reserved_delta: number
  stock_before: number
  stock_after: number
  reserved_before: number
  reserved_after: number
  order_id: string | null
  actor_type: string
  actor_id: string | null
  actor_label: string
  ip: string | null
  created_at: string
}

export function getToken(): string | null {
  return localStorage.getItem(TOKEN_KEY)
}

// Who is signed in; `operator` doesn't see what only the owner can change.
export const currentUser = ref<PublicUser | null>(null)
export const isOwner = computed(() => currentUser.value?.role === 'admin')

export async function loadCurrentUser() {
  if (!currentUser.value && getToken()) {
    currentUser.value = await apiRequest<PublicUser>('/api/v1/admin/auth/me').catch(() => null)
  }
  return currentUser.value
}

export function setToken(token: string) {
  currentUser.value = null
  localStorage.setItem(TOKEN_KEY, token)
  void loadStoreFormat()
}

export function clearToken() {
  currentUser.value = null
  localStorage.removeItem(TOKEN_KEY)
  sessionStorage.removeItem('oxidstore_ai_chat')
}

// Store money format: loaded once from the admin settings, pt-BR/BRL until then.
export const storeLocale = ref('pt-BR')
export const storeCurrency = ref('BRL')

export function applyStoreFormat(settings: Pick<StoreSettings, 'default_locale' | 'default_currency'>) {
  if (settings.default_locale) storeLocale.value = settings.default_locale
  if (settings.default_currency) storeCurrency.value = settings.default_currency
}

let storeFormatLoaded = false

export async function loadStoreFormat(force = false): Promise<void> {
  if ((storeFormatLoaded && !force) || !getToken()) return
  storeFormatLoaded = true
  try {
    applyStoreFormat(await apiRequest<StoreSettings>('/api/v1/admin/settings'))
  } catch {
    storeFormatLoaded = false
  }
}

export function currencySymbol(): string {
  try {
    const parts = new Intl.NumberFormat(storeLocale.value, {
      style: 'currency',
      currency: storeCurrency.value,
    }).formatToParts(0)
    return parts.find((p) => p.type === 'currency')?.value ?? storeCurrency.value
  } catch {
    return storeCurrency.value
  }
}

export interface SalesTotals {
  net_revenue_cents: number
  refunded_cents: number
  paid_orders: number
  orders: number
  average_ticket_cents: number
}

export interface Ranked {
  name: string
  quantity: number
  revenue_cents: number
}

export interface ProductMargin {
  product_id: string
  title: string
  units: number
  revenue_cents: number
  cost_cents: number
  margin_cents: number
  margin_pct: number | null
}

export interface SalesReport {
  days: number
  current: SalesTotals
  previous: SalesTotals
  daily: { date: string; revenue_cents: number; orders: number }[]
  top_products: Ranked[]
  payment_methods: Ranked[]
  new_customers: number
  returning_customers: number
  products_margin: ProductMargin[]
  items_without_cost: number
}

export interface StoreAlert {
  kind: string
  severity: 'critical' | 'warning'
  count: number
  examples: string[]
  keys: string[]
}

export interface StockRow {
  product_id: string
  name: string
  sku: string
  available: number
  sold_30d: number
  days_left: number | null
}

export interface StoreHealth {
  alerts: StoreAlert[]
  restock: StockRow[]
  idle: StockRow[]
  stock_cost_cents: number
}

export function formatCents(cents: number): string {
  try {
    return (cents / 100).toLocaleString(storeLocale.value, {
      style: 'currency',
      currency: storeCurrency.value,
    })
  } catch {
    return (cents / 100).toFixed(2)
  }
}

export async function apiRequest<T>(
  path: string,
  options: RequestInit = {},
): Promise<T> {
  const token = getToken()
  const headers = new Headers(options.headers || {})

  if (token) {
    headers.set('Authorization', `Bearer ${token}`)
  }

  const isFormData = options.body instanceof FormData
  if (!isFormData && options.body && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }

  const res = await fetch(path, { ...options, headers })

  if (res.status === 401) {
    clearToken()
    if (!window.location.pathname.endsWith('/login')) {
      window.location.href = '/admin/login'
    }
    throw new Error(
      window.location.pathname.endsWith('/login') ? t('login.invalid') : t('api.sessionExpired'),
    )
  }

  if (!res.ok) {
    let msg = t('api.httpError', { status: res.status })
    try {
      const err = await res.json()
      msg = err.description || err.error || msg
    } catch {
      // ignora resposta não-JSON
    }
    throw new Error(msg)
  }

  if (res.status === 204 || res.headers.get('content-length') === '0') {
    return undefined as T
  }

  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}

if (getToken()) void loadStoreFormat()

export interface TrackingScript {
  category: 'analytics' | 'marketing'
  src: string
  attributes: Record<string, string>
}

export interface LegalPage {
  slug: 'privacy' | 'terms'
  title: string
  content: string
  updated_at: string | null
}

export interface Shipment {
  id: string
  order_id: string
  carrier: string
  tracking_code: string | null
  tracking_url: string | null
  status: 'preparing' | 'shipped' | 'delivered' | 'failed'
}

export interface ReturnRequest {
  id: string
  order_id: string
  order_number: string
  status: 'requested' | 'approved' | 'rejected' | 'received' | 'canceled'
  reason: string
  store_note: string | null
  return_code: string | null
  return_url: string | null
  restocked: boolean
  created_at: string
  items: { order_item_id: string; title: string; sku: string; quantity: number }[]
}

export interface Refund {
  id: string
  order_id: string
  amount_cents: number
  method: 'manual' | 'gateway'
  status: 'pending' | 'completed' | 'failed'
  note: string | null
  created_at: string
}

export interface AfterSales {
  shipments: Shipment[]
  returns: ReturnRequest[]
  refunds: Refund[]
  refunded_cents: number
}

export interface PluginOutboundReport {
  retention_days: number
  destinations: {
    host: string
    requests: number
    blocked: number
    failed: number
    request_bytes: number
    response_bytes: number
    last_at: string
  }[]
}

export interface PluginJob {
  id: string
  event_type: string
  status: 'pending' | 'done' | 'failed'
  attempts: number
  last_error: string | null
  created_at: string
}

export interface CatalogImport {
  import_id: string
  source: string
  status: 'preview' | 'applying' | 'applied' | 'reverting' | 'reverted'
  created_by: string
  created_at: string
  confirmation_code?: string
  summary?: Record<string, number>
  matching_rows?: number
  rows?: {
    row: number
    sku: string
    product: string
    action: string
    changes?: Record<string, [unknown, unknown]>
    values?: Record<string, unknown>
    errors?: string[]
    warnings?: string[]
  }[]
  result?: Record<string, number> & {
    failed?: { row: number; sku: string; error: string }[]
    kept?: { product_id: string; reason: string }[]
  }
}

export interface ReviewImage {
  id: string
  url: string
  position: number
}

export interface AdminReview {
  id: string
  product_id: string
  product_title: string
  product_slug: string
  customer_id: string
  customer_name: string
  customer_email: string
  order_id: string | null
  rating: number
  title: string | null
  body: string
  status: 'pending' | 'approved' | 'rejected'
  owner_reply: string | null
  images: ReviewImage[]
  created_at: string
  updated_at: string
  moderated_at: string | null
}

export interface ReviewPage {
  enabled: boolean
  counts: { pending: number; approved: number; rejected: number }
  items: AdminReview[]
  page: number
  per_page: number
  total: number
}
