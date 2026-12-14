<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  apiRequest,
  applyStoreFormat,
  type InstallmentRule,
  type MediaAsset,
  type PluginView,
  type PublicUser,
  type StoreSettings,
  type UpdateCheckResult,
} from '../lib/api'
import { ACCENT_PRESETS, applyPrimaryAccent, currentPrimaryHex, type AccentPreset } from '../lib/theme'
import { AVAILABLE_LOCALES, currentLocale, setLocale, t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import { confirmDialog } from '../lib/confirm'

const CURRENCY_CODES = ['BRL', 'USD', 'EUR', 'GBP', 'JPY', 'ARS', 'MXN']

function currencyName(code: string): string {
  try {
    const name = new Intl.DisplayNames([currentLocale.value], { type: 'currency' }).of(code)
    return `${code} · ${name ?? code}`
  } catch {
    return code
  }
}

const CURRENCY_OPTIONS = computed(() =>
  CURRENCY_CODES.map((code) => ({ code, label: currencyName(code) })),
)

const STORE_LOCALES = [
  { code: 'pt-BR', label: 'Português (Brasil)' },
  { code: 'en-US', label: 'English (US)' },
  { code: 'es-ES', label: 'Español' },
]

const me = ref<PublicUser | null>(null)
const activeHex = ref(currentPrimaryHex())

const storeForm = reactive({
  store_name: 'OxidStore',
  store_description: '',
  support_email: '',
  default_locale: 'pt-BR',
  default_currency: 'BRL',
  accepted_currencies: ['BRL'] as string[],
  country_code: 'BR',
  timezone: 'America/Sao_Paulo',
  weight_unit: 'g',
  dimension_unit: 'cm',
  shipping_origin_zip: '',
  allow_ai_crawlers: true,
  customer_messages_enabled: true,
  require_customer_document: false,
  price_request_url: '',
  customer_login_mode: 'password',
  alert_digest_enabled: true,
  brand_color: '',
  logo_url: '',
})
const savingStore = ref(false)

// Card installments. The money fields are in reais; the server takes cents.
const installmentRules = ref<InstallmentRule[]>([])
const minInstallment = ref('5.00')
const minInstallmentsOrder = ref('0')
const savingInstallments = ref(false)
// Installments need an active payment plugin that takes cards and declares `supports_installments`.
// Until the list loads (or if it fails) nothing is warned about.
const installmentsSupported = ref(true)
const installmentsConfigured = computed(() => installmentRules.value.length > 0)

async function loadInstallmentSupport() {
  try {
    const plugins = await apiRequest<PluginView[]>('/api/v1/admin/plugins')
    installmentsSupported.value = plugins.some(
      (p) =>
        p.is_active &&
        p.plugin_type === 'payment' &&
        p.manifest.supports_installments === true &&
        (p.manifest.payment_methods ?? []).includes('credit_card'),
    )
  } catch {
    // keeps the notice hidden; apiRequest already reports the error
  }
}
const installments = useFeedback()

function addInstallmentRule() {
  const last = installmentRules.value[installmentRules.value.length - 1]
  const from = last ? Math.min(last.to + 1, 21) : 2
  installmentRules.value.push({ from, to: Math.min(from + 4, 21), fee_percent: 0 })
}

function removeInstallmentRule(index: number) {
  installmentRules.value.splice(index, 1)
}

function toCents(value: string): number {
  const n = Number(String(value).replace(',', '.'))
  return Number.isFinite(n) ? Math.round(n * 100) : NaN
}

function reaisText(cents: number): string {
  return (cents / 100).toFixed(2)
}

async function saveInstallments() {
  const minCents = toCents(minInstallment.value)
  const minOrderCents = toCents(minInstallmentsOrder.value)
  if (Number.isNaN(minCents) || Number.isNaN(minOrderCents)) {
    installments.showError(t('set.inst.badNumber'))
    return
  }
  savingInstallments.value = true
  installments.clear()
  try {
    const saved = await apiRequest<StoreSettings>('/api/v1/admin/settings', {
      method: 'PUT',
      body: JSON.stringify({
        installment_rules: installmentRules.value.map((r) => ({
          from: Number(r.from),
          to: Number(r.to),
          fee_percent: Number(r.fee_percent),
        })),
        min_installment_cents: minCents,
        min_installments_order_cents: minOrderCents,
      }),
    })
    installmentRules.value = saved.installment_rules.map((r) => ({ ...r }))
    minInstallment.value = reaisText(saved.min_installment_cents)
    minInstallmentsOrder.value = reaisText(saved.min_installments_order_cents)
    installments.showSuccess(t('set.inst.saved'))
  } catch (err) {
    installments.showError(err instanceof Error ? err : t('set.inst.saveFail'))
  } finally {
    savingInstallments.value = false
  }
}
const logoPicker = ref(false)

function pickLogo(asset: MediaAsset) {
  storeForm.logo_url = asset.url
  logoPicker.value = false
}
const store = useFeedback()
const update = useFeedback()

const updateInfo = ref<UpdateCheckResult | null>(null)
const checkingUpdate = ref(false)
const triggeringUpdate = ref(false)

function pickAccent(preset: AccentPreset) {
  applyPrimaryAccent(preset.hex, preset.onHex)
  activeHex.value = preset.hex
}

function toggleAcceptedCurrency(code: string) {
  if (code === storeForm.default_currency) return
  const idx = storeForm.accepted_currencies.indexOf(code)
  if (idx >= 0) {
    storeForm.accepted_currencies.splice(idx, 1)
  } else {
    storeForm.accepted_currencies.push(code)
  }
}

function onDefaultCurrencyChange() {
  if (!storeForm.accepted_currencies.includes(storeForm.default_currency)) {
    storeForm.accepted_currencies.unshift(storeForm.default_currency)
  }
}

async function loadStoreSettings() {
  try {
    const s = await apiRequest<StoreSettings>('/api/v1/admin/settings')
    storeForm.store_name = s.store_name
    storeForm.store_description = s.store_description || ''
    storeForm.support_email = s.support_email || ''
    storeForm.default_locale = s.default_locale
    storeForm.default_currency = s.default_currency
    storeForm.accepted_currencies = [...s.accepted_currencies]
    storeForm.country_code = s.country_code
    storeForm.timezone = s.timezone
    storeForm.weight_unit = s.weight_unit
    storeForm.dimension_unit = s.dimension_unit
    storeForm.shipping_origin_zip = s.shipping_origin_zip || ''
    storeForm.allow_ai_crawlers = s.allow_ai_crawlers
    storeForm.customer_messages_enabled = s.customer_messages_enabled
    storeForm.require_customer_document = s.require_customer_document
    storeForm.price_request_url = s.price_request_url ?? ''
    storeForm.customer_login_mode = s.customer_login_mode
    storeForm.alert_digest_enabled = s.alert_digest_enabled
    storeForm.brand_color = s.brand_color || ''
    storeForm.logo_url = s.logo_url || ''
    installmentRules.value = (s.installment_rules ?? []).map((r) => ({ ...r }))
    minInstallment.value = reaisText(s.min_installment_cents ?? 500)
    minInstallmentsOrder.value = reaisText(s.min_installments_order_cents ?? 0)
  } catch (err) {
    store.showError(err instanceof Error ? err : t('set.storeLoadFail'))
  }
}

async function saveStoreSettings() {
  savingStore.value = true
  store.clear()
  try {
    const saved = await apiRequest<StoreSettings>('/api/v1/admin/settings', {
      method: 'PUT',
      body: JSON.stringify({
        store_name: storeForm.store_name,
        store_description: storeForm.store_description,
        support_email: storeForm.support_email,
        default_locale: storeForm.default_locale,
        default_currency: storeForm.default_currency,
        accepted_currencies: storeForm.accepted_currencies,
        country_code: storeForm.country_code,
        timezone: storeForm.timezone,
        weight_unit: storeForm.weight_unit,
        dimension_unit: storeForm.dimension_unit,
        shipping_origin_zip: storeForm.shipping_origin_zip,
        allow_ai_crawlers: storeForm.allow_ai_crawlers,
        customer_messages_enabled: storeForm.customer_messages_enabled,
        require_customer_document: storeForm.require_customer_document,
        price_request_url: storeForm.price_request_url,
        customer_login_mode: storeForm.customer_login_mode,
        alert_digest_enabled: storeForm.alert_digest_enabled,
        brand_color: storeForm.brand_color,
        logo_url: storeForm.logo_url,
      }),
    })
    storeForm.accepted_currencies = [...saved.accepted_currencies]
    applyStoreFormat(saved)
    store.showSuccess(t('set.storeSaved'))
  } catch (err) {
    store.showError(err instanceof Error ? err : t('set.storeSaveFail'))
  } finally {
    savingStore.value = false
  }
}

async function checkUpdate() {
  checkingUpdate.value = true
  try {
    updateInfo.value = await apiRequest<UpdateCheckResult>('/api/v1/admin/system/update-check')
  } catch (err) {
    update.showError(err instanceof Error ? err : t('set.updateCheckFail'))
  } finally {
    checkingUpdate.value = false
  }
}

async function triggerUpdate() {
  if (!await confirmDialog(t('set.confirmUpdate'))) return
  triggeringUpdate.value = true
  update.clear()
  try {
    const res = await apiRequest<{ triggered: boolean; message: string }>(
      '/api/v1/admin/system/update-trigger',
      { method: 'POST' },
    )
    update.showSuccess(res.message)
    const poll = setInterval(async () => {
      try {
        const health = await fetch('/_health')
        if (health.ok) {
          clearInterval(poll)
          window.location.reload()
        }
      } catch {
        // servidor reiniciando
      }
    }, 3000)
  } catch (err) {
    update.showError(err instanceof Error ? err : t('set.updateTriggerFail'))
    triggeringUpdate.value = false
  }
}

// Tabs. The active one lives in the URL (?tab=...) so reload and links keep it. Every panel stays
// mounted (v-show), so edits survive a tab switch and one Save still sends the whole store form.
const TABS = [
  { id: 'store', label: 'set.tab.store' },
  { id: 'checkout', label: 'set.tab.checkout' },
  { id: 'shipping', label: 'set.tab.shipping' },
  { id: 'notifications', label: 'set.tab.notifications' },
  { id: 'appearance', label: 'set.tab.appearance' },
  { id: 'system', label: 'set.tab.system' },
]
// Tabs whose fields belong to the store form saved by the bar at the bottom.
const STORE_FORM_TABS = ['store', 'checkout', 'shipping', 'notifications']
const route = useRoute()
const router = useRouter()
const activeTab = computed(() => {
  const q = Array.isArray(route.query.tab) ? route.query.tab[0] : route.query.tab
  return TABS.some((tb) => tb.id === q) ? (q as string) : TABS[0].id
})
const showStoreSave = computed(() => STORE_FORM_TABS.includes(activeTab.value))

function showInvalidTab(event: Event) {
  const panel = (event.target as HTMLElement).closest('[role="tabpanel"]')
  const id = panel?.id.replace('settings-panel-', '')
  if (id && id !== activeTab.value) selectTab(id)
}

function selectTab(id: string, focus = false) {
  router.replace({ query: { ...route.query, tab: id } })
  if (focus) nextTick(() => document.getElementById(`settings-tab-${id}`)?.focus())
}

function onTabKeydown(e: KeyboardEvent) {
  const idx = TABS.findIndex((tb) => tb.id === activeTab.value)
  let next = -1
  if (e.key === 'ArrowRight') next = (idx + 1) % TABS.length
  else if (e.key === 'ArrowLeft') next = (idx - 1 + TABS.length) % TABS.length
  else if (e.key === 'Home') next = 0
  else if (e.key === 'End') next = TABS.length - 1
  if (next < 0) return
  e.preventDefault()
  selectTab(TABS[next].id, true)
}

// The installments block sits inside the store form, so Enter in one of its fields saves the
// installments (as before) instead of submitting the store form.
function onInstallmentsEnter(e: KeyboardEvent) {
  if ((e.target as HTMLElement).tagName !== 'INPUT') return
  e.preventDefault()
  saveInstallments()
}

onMounted(async () => {
  try {
    me.value = await apiRequest<PublicUser>('/api/v1/admin/auth/me')
  } catch {
    // tratado pelo apiRequest
  }
  await Promise.all([loadStoreSettings(), checkUpdate(), loadInstallmentSupport()])
})
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="label" style="margin-bottom: 8px">{{ t('settings.eyebrow') }}</div>
        <h1 class="display display--md">{{ t('settings.title') }}</h1>
      </div>
      <span class="label" lang="ja">設定 · SETTEI</span>
    </header>

    <div class="tabs settings-tabs" role="tablist" :aria-label="t('settings.title')" @keydown="onTabKeydown">
      <button
        v-for="tab in TABS"
        :id="`settings-tab-${tab.id}`"
        :key="tab.id"
        type="button"
        role="tab"
        class="tab"
        :aria-selected="activeTab === tab.id"
        :aria-controls="`settings-panel-${tab.id}`"
        :tabindex="activeTab === tab.id ? 0 : -1"
        @click="selectTab(tab.id)"
      >
        {{ t(tab.label) }}
      </button>
    </div>

    <FeedbackBar :error="store.error.value" :feedback="store.feedback.value" />

    <!-- An invalid field in a hidden tab blocks Save without a word: open its tab. -->
    <form class="settings-form" @submit.prevent="saveStoreSettings" @invalid.capture="showInvalidTab">
      <div id="settings-panel-store" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-store" v-show="activeTab === 'store'">
      <section class="card col-12" style="display: grid; gap: 18px">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.tab.storeIdentity') }}</span>
        </div>
          <div class="ob-grid-auto">
            <div class="field-wrap">
              <label class="label" for="set-name">{{ t('set.storeName') }}</label>
              <input id="set-name" v-model="storeForm.store_name" class="field" required />
            </div>
            <div class="field-wrap">
              <label class="label" for="set-email">{{ t('set.supportEmail') }}</label>
              <input id="set-email" v-model="storeForm.support_email" type="email" class="field" :placeholder="t('set.supportEmailPh')" />
            </div>
            <div class="field-wrap">
              <label class="label" for="set-locale">{{ t('set.storeLocale') }}</label>
              <select id="set-locale" v-model="storeForm.default_locale" class="field">
                <option v-for="loc in STORE_LOCALES" :key="loc.code" :value="loc.code">
                  {{ loc.code }} · {{ loc.label }}
                </option>
              </select>
            </div>
          </div>

          <div class="ob-grid-auto">
            <div class="field-wrap">
              <label class="label" for="set-color">{{ t('set.brandColor') }}</label>
              <div class="ob-row" style="gap: 8px">
                <input id="set-color-pick" type="color" :value="storeForm.brand_color || '#1f2937'" :aria-label="t('set.brandColor')" style="width: 44px; height: 38px; padding: 2px" @input="storeForm.brand_color = ($event.target as HTMLInputElement).value" />
                <input id="set-color" v-model="storeForm.brand_color" class="field mono" placeholder="#1f2937" maxlength="7" style="max-width: 130px" />
              </div>
              <p class="muted" style="margin: 4px 0 0; font-size: 12px">{{ t('set.brandColorHint') }}</p>
            </div>
            <div class="field-wrap">
              <span class="label">{{ t('set.logo') }}</span>
              <div class="ob-row" style="gap: 10px">
                <img v-if="storeForm.logo_url" :src="storeForm.logo_url" alt="" style="height: 40px; max-width: 160px; object-fit: contain; background: var(--color-surface-2, #f3f4f6); border-radius: 6px; padding: 4px" />
                <button type="button" class="btn" @click="logoPicker = true">{{ storeForm.logo_url ? t('set.logoChange') : t('set.logoPick') }}</button>
                <button v-if="storeForm.logo_url" type="button" class="btn" @click="storeForm.logo_url = ''">{{ t('set.logoRemove') }}</button>
              </div>
              <p class="muted" style="margin: 4px 0 0; font-size: 12px">{{ t('set.logoHint') }}</p>
            </div>
          </div>

          <div class="field-wrap">
            <label class="label" for="set-desc">{{ t('set.storeDesc') }}</label>
            <input
              id="set-desc"
              v-model="storeForm.store_description"
              class="field"
              :placeholder="t('set.storeDescPh')"
            />
          </div>

          <div class="ob-grid-auto ob-grid-auto--sm">
            <div class="field-wrap">
              <label class="label" for="set-country">{{ t('set.country') }}</label>
              <input id="set-country" v-model="storeForm.country_code" class="field mono" maxlength="2" placeholder="BR" />
            </div>
            <div class="field-wrap">
              <label class="label" for="set-tz">{{ t('set.timezone') }}</label>
              <input id="set-tz" v-model="storeForm.timezone" class="field mono" placeholder="America/Sao_Paulo" />
            </div>
          </div>
          <div class="field-wrap">
            <label class="ob-row" style="gap: 8px; font-size: 14px">
              <input v-model="storeForm.allow_ai_crawlers" type="checkbox" />
              {{ t('set.allowAi') }}
            </label>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.allowAiHint') }}</p>
            <p class="mono" style="margin: 0; font-size: 12px; display: flex; flex-wrap: wrap; gap: 12px">
              <a v-for="file in ['/robots.txt', '/sitemap.xml', '/llms.txt']" :key="file" :href="file" target="_blank" rel="noopener">{{ file }}</a>
            </p>
          </div>

      </section>
      </div>
      <div id="settings-panel-checkout" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-checkout" v-show="activeTab === 'checkout'">
      <section class="card col-12" style="display: grid; gap: 18px">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.tab.checkoutCard') }}</span>
        </div>
          <div class="ob-grid-auto ob-grid-auto--sm">
            <div class="field-wrap">
              <label class="label" for="set-currency">{{ t('set.currency') }}</label>
              <select id="set-currency" v-model="storeForm.default_currency" class="field" @change="onDefaultCurrencyChange">
                <option v-for="cur in CURRENCY_OPTIONS" :key="cur.code" :value="cur.code">
                  {{ cur.label }}
                </option>
              </select>
            </div>
          </div>
          <div class="field-wrap" role="group" aria-labelledby="set-accepted-label">
            <span id="set-accepted-label" class="label">{{ t('set.acceptedCur') }}</span>
            <div class="ob-row" style="flex-wrap: wrap">
              <button
                v-for="cur in CURRENCY_OPTIONS"
                :key="cur.code"
                type="button"
                class="btn btn--sm"
                :class="{
                  'btn--primary': storeForm.accepted_currencies.includes(cur.code),
                }"
                :disabled="cur.code === storeForm.default_currency"
                :aria-pressed="storeForm.accepted_currencies.includes(cur.code)"
                @click="toggleAcceptedCurrency(cur.code)"
              >
                {{ cur.code }}
                <span v-if="cur.code === storeForm.default_currency" style="opacity: 0.75">· {{ t('set.defaultTag') }}</span>
              </button>
            </div>
          </div>

          <div class="field-wrap">
            <label class="label" for="set-login-mode">{{ t('set.loginMode') }}</label>
            <select id="set-login-mode" v-model="storeForm.customer_login_mode" class="field">
              <option value="password">{{ t('set.loginModePassword') }}</option>
              <option value="both">{{ t('set.loginModeBoth') }}</option>
              <option value="code">{{ t('set.loginModeCode') }}</option>
            </select>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.loginModeHint') }}</p>
          </div>

          <div class="field-wrap">
            <label class="ob-row" style="gap: 8px; font-size: 14px">
              <input v-model="storeForm.require_customer_document" type="checkbox" />
              {{ t('settings.requireDocument') }}
            </label>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('settings.requireDocumentHelp') }}</p>
          </div>

          <div class="field-wrap">
            <label class="label" for="set-price-request">{{ t('set.priceRequestUrl') }}</label>
            <input id="set-price-request" v-model="storeForm.price_request_url" class="field" inputmode="url" maxlength="500" placeholder="https://wa.me/5511999999999" />
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.priceRequestUrlHint') }}</p>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.priceRequestUrlPlaceholders') }}</p>
          </div>

      </section>
      <section class="card col-12" style="display: grid; gap: 14px" @keydown.enter="onInstallmentsEnter">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.inst.card') }}</span>
        </div>
        <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.inst.hint') }}</p>
        <p v-if="installmentsConfigured && !installmentsSupported" class="muted" role="alert" style="margin: 0; font-size: 13px; color: var(--color-primary)">
          {{ t('set.inst.unsupported') }}
        </p>
        <FeedbackBar :error="installments.error.value" :feedback="installments.feedback.value" />
          <p v-if="installmentRules.length === 0" class="muted" style="margin: 0">{{ t('set.inst.empty') }}</p>
          <table v-else class="table">
            <thead>
              <tr>
                <th>{{ t('set.inst.from') }}</th>
                <th>{{ t('set.inst.to') }}</th>
                <th>{{ t('set.inst.fee') }}</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(rule, index) in installmentRules" :key="index">
                <td><input v-model.number="rule.from" form="set-installments-form" type="number" min="1" max="21" step="1" class="field" style="width: 90px" :aria-label="t('set.inst.from')" /></td>
                <td><input v-model.number="rule.to" form="set-installments-form" type="number" min="1" max="21" step="1" class="field" style="width: 90px" :aria-label="t('set.inst.to')" /></td>
                <td><input v-model.number="rule.fee_percent" form="set-installments-form" type="number" min="0" max="100" step="0.01" class="field" style="width: 110px" :aria-label="t('set.inst.fee')" /></td>
                <td><button type="button" class="btn" @click="removeInstallmentRule(index)">{{ t('set.inst.remove') }}</button></td>
              </tr>
            </tbody>
          </table>
          <div><button type="button" class="btn" :disabled="installmentRules.length >= 20" @click="addInstallmentRule">{{ t('set.inst.add') }}</button></div>
          <div class="ob-grid-auto">
            <div class="field-wrap">
              <label class="label" for="set-inst-min">{{ t('set.inst.min') }}</label>
              <input id="set-inst-min" v-model="minInstallment" class="field" inputmode="decimal" />
              <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.inst.minHint') }}</p>
            </div>
            <div class="field-wrap">
              <label class="label" for="set-inst-order">{{ t('set.inst.minOrder') }}</label>
              <input id="set-inst-order" v-model="minInstallmentsOrder" class="field" inputmode="decimal" />
              <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.inst.minOrderHint') }}</p>
            </div>
          </div>
          <div class="ob-row" style="justify-content: flex-end">
            <button type="button" class="btn btn--primary" :disabled="savingInstallments" @click="saveInstallments">
              {{ savingInstallments ? t('ax.saving') : t('set.inst.save') }}
            </button>
          </div>
      </section>
      </div>
      <div id="settings-panel-shipping" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-shipping" v-show="activeTab === 'shipping'">
      <section class="card col-12" style="display: grid; gap: 18px">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.tab.shippingCard') }}</span>
        </div>
          <div class="ob-grid-auto ob-grid-auto--sm">
            <div class="field-wrap">
              <label class="label" for="set-weight">{{ t('set.weightUnit') }}</label>
              <select id="set-weight" v-model="storeForm.weight_unit" class="field">
                <option v-for="u in ['g', 'kg', 'lb', 'oz']" :key="u" :value="u">{{ t(`set.unit.${u}`) }}</option>
              </select>
            </div>
            <div class="field-wrap">
              <label class="label" for="set-dim">{{ t('set.dimUnit') }}</label>
              <select id="set-dim" v-model="storeForm.dimension_unit" class="field">
                <option v-for="u in ['cm', 'mm', 'in']" :key="u" :value="u">{{ t(`set.unit.${u}`) }}</option>
              </select>
            </div>
            <div class="field-wrap">
              <label class="label" for="set-origin-zip">{{ t('set.shippingOriginZip') }}</label>
              <input
                id="set-origin-zip"
                v-model="storeForm.shipping_origin_zip"
                class="field mono"
                maxlength="20"
                :placeholder="t('set.shippingOriginZipPh')"
              />
            </div>
          </div>
      </section>
      </div>
      <div id="settings-panel-notifications" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-notifications" v-show="activeTab === 'notifications'">
      <section class="card col-12" style="display: grid; gap: 18px">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.tab.notificationsCard') }}</span>
        </div>
          <div class="field-wrap">
            <label class="ob-row" style="gap: 8px; font-size: 14px">
              <input v-model="storeForm.customer_messages_enabled" type="checkbox" />
              {{ t('set.customerMessages') }}
            </label>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.customerMessagesHint') }}</p>
          </div>

          <div class="field-wrap">
            <label class="ob-row" style="gap: 8px; font-size: 14px">
              <input v-model="storeForm.alert_digest_enabled" type="checkbox" />
              {{ t('set.alertDigest') }}
            </label>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('set.alertDigestHint') }}</p>
          </div>

      </section>
      </div>

      <div v-show="showStoreSave" class="settings-savebar ob-row" style="justify-content: space-between">
        <span class="mono muted" style="font-size: 12px">
          {{ t('set.exposed') }}
        </span>
        <button type="submit" class="btn btn--primary" :disabled="savingStore">
          {{ savingStore ? t('ax.saving') : t('set.saveStore') }}
        </button>
      </div>
    </form>

      <div id="settings-panel-appearance" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-appearance" v-show="activeTab === 'appearance'">
      <section class="card col-6">
        <div class="card__head"><span>{{ t('settings.sessionCard') }}</span></div>
        <ul v-if="me" class="list">
          <li><span class="muted">{{ t('settings.name') }}</span><span>{{ me.name }}</span></li>
          <li><span class="muted">{{ t('settings.email') }}</span><span class="mono">{{ me.email }}</span></li>
          <li><span class="muted">{{ t('settings.role') }}</span><span class="tag tag--primary">{{ me.role }}</span></li>
        </ul>
      </section>

      <section class="card col-6">
        <div class="card__head"><span>{{ t('settings.languageCard') }}</span></div>
        <p class="muted" style="margin: 0 0 18px; font-size: 14px">
          {{ t('settings.languageDesc') }}
        </p>
        <div class="ob-row">
          <button
            v-for="loc in AVAILABLE_LOCALES"
            :key="loc.code"
            type="button"
            class="btn btn--sm"
            :class="{ 'btn--primary': currentLocale === loc.code }"
            :aria-pressed="currentLocale === loc.code"
            @click="setLocale(loc.code)"
          >
            {{ loc.short }} · {{ loc.label }}
          </button>
        </div>
      </section>

      <section class="card col-6">
        <div class="card__head"><span>{{ t('settings.accentCard') }}</span></div>
        <p class="muted" style="margin: 0 0 18px; font-size: 14px">
          {{ t('settings.accentDesc') }}
        </p>
        <div class="ob-row">
          <button
            v-for="preset in ACCENT_PRESETS"
            :key="preset.hex"
            type="button"
            class="ob-swatch"
            :style="{
              background: preset.hex,
              outline: activeHex === preset.hex ? '2px solid var(--color-white)' : 'none',
              outlineOffset: '3px',
            }"
            :aria-label="preset.name"
            :aria-pressed="activeHex === preset.hex"
            :title="preset.name"
            @click="pickAccent(preset)"
          ></button>
          <span class="mono muted" style="margin-left: 8px">{{ activeHex }}</span>
        </div>
      </section>

      </div>
      <div id="settings-panel-system" class="bento" role="tabpanel" tabindex="0" aria-labelledby="settings-tab-system" v-show="activeTab === 'system'">
      <section class="card col-6">
        <div class="card__head"><span>{{ t('settings.archCard') }}</span></div>
        <ul class="list">
          <li><span class="muted">Core Engine</span><span class="mono">Rust · Loco.rs 1.4 · SeaORM 2.0</span></li>
          <li><span class="muted">Admin &amp; Store</span><span class="mono">Vue 3 · TypeScript · rust-embed</span></li>
          <li><span class="muted">Plugin Sandbox</span><span class="mono">Extism · WebAssembly</span></li>
        </ul>
      </section>

      <section class="card col-12" style="display: grid; gap: 16px">
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('set.updateCard') }}</span>
        </div>

        <FeedbackBar :error="update.error.value" :feedback="update.feedback.value" />

        <div v-if="updateInfo" class="ob-row" style="justify-content: space-between">
          <div class="ob-row">
            <span class="tag">{{ t('set.currentVersion', { version: updateInfo.current_version }) }}</span>
            <span
              v-if="updateInfo.latest_version"
              class="tag"
              :class="{ 'tag--primary': updateInfo.update_available }"
            >
              {{ t('set.latestVersion', { version: updateInfo.latest_version }) }}
            </span>
            <span
              class="status"
              :class="{ 'status--on': updateInfo.update_available }"
            >
              {{ updateInfo.update_available ? t('set.newVersion') : t('set.upToDate') }}
            </span>
          </div>

          <div class="ob-row">
            <a
              v-if="updateInfo.release_url"
              :href="updateInfo.release_url"
              target="_blank"
              rel="noopener noreferrer"
              class="btn btn--sm"
            >
              {{ t('set.releaseNotes') }}
            </a>
            <button type="button" class="btn btn--sm" :disabled="checkingUpdate" @click="checkUpdate">
              {{ checkingUpdate ? t('set.checking') : t('set.checkNow') }}
            </button>
            <button
              v-if="updateInfo.can_auto_update"
              type="button"
              class="btn btn--primary btn--sm"
              :disabled="triggeringUpdate"
              @click="triggerUpdate"
            >
              {{ triggeringUpdate ? t('set.updating') : t('set.updateNow') }}
            </button>
          </div>
        </div>

        <p v-if="updateInfo?.message" class="muted" style="margin: 0; font-size: 13px">
          {{ updateInfo.message }}
        </p>

        <div
          v-if="updateInfo && !updateInfo.can_auto_update"
          class="mono muted"
          style="font-size: 12px; padding: 12px 14px; background: var(--color-surface2); border: 1px solid var(--color-hairline); border-radius: var(--radius-control)"
        >
          {{ t('set.manualUpdate') }}
        </div>
      </section>
      </div>

    <MediaPickerModal v-if="logoPicker" @select="pickLogo" @close="logoPicker = false" />
  </div>
</template>

<style scoped>
.settings-tabs { overflow-x: auto; flex-wrap: nowrap; margin-bottom: 20px; }
.settings-tabs .tab { white-space: nowrap; }
.settings-form { display: block; }
.settings-form > .bento { margin-bottom: 0; }
.settings-savebar {
  position: sticky;
  bottom: 0;
  z-index: 5;
  margin-top: 16px;
  padding: 12px 0;
  background: var(--color-canvas);
  border-top: 1px solid var(--color-hairline);
}
[role='tabpanel']:focus-visible { outline: 1px dashed var(--color-primary); outline-offset: 4px; }
</style>
