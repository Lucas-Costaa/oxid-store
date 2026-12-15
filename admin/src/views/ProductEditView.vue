<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import {
  apiRequest,
  formatCents,
  type CollectionModel,
  type LicenseMode,
  type ManufacturerModel,
  type MediaAsset,
  type ProductDetail,
  type VariantDto,
} from '../lib/api'
import { statusLabel, t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import { deleteOrArchiveProduct } from '../composables/useProductDelete'
import FeedbackBar from '../components/FeedbackBar.vue'
import MoneyInput from '../components/MoneyInput.vue'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import EntityAuditHistory from '../components/EntityAuditHistory.vue'
import ProductFiles from '../components/ProductFiles.vue'
import ProductLicenseKeys from '../components/ProductLicenseKeys.vue'
import { confirmDanger } from '../lib/confirm'

type Tab = 'general' | 'fiscal' | 'variants' | 'media' | 'files' | 'history'

interface VariantForm {
  sku: string
  title: string
  price: number | null
  compare: number | null
  cost: number | null
  gtin: string
  external_id: string
  stock: number
  weight_grams: number
  length_cm: number
  width_cm: number
  height_cm: number
}

const route = useRoute()
const router = useRouter()
const { error, feedback, showError, showSuccess, clear } = useFeedback()

const product = ref<ProductDetail | null>(null)
const allCollections = ref<CollectionModel[]>([])
const allManufacturers = ref<ManufacturerModel[]>([])
const showInlineMfg = ref(false)
const inlineMfgName = ref('')
const creatingMfg = ref(false)
const activeTab = ref<Tab>('general')
const loading = ref(true)
const saving = ref(false)
const pickerTarget = ref<{ kind: 'product' } | { kind: 'variant'; variantId: string } | null>(null)
const historyRef = ref<InstanceType<typeof EntityAuditHistory> | null>(null)

const auditEntityIds = computed(() =>
  product.value ? [product.value.id, ...product.value.variants.map((v) => v.id)] : [],
)

const form = reactive({
  title: '',
  slug: '',
  manufacturer_id: '',
  ncm: '',
  origin_code: '',
  external_id: '',
  status: 'draft' as 'draft' | 'active' | 'archived',
  product_type: 'physical' as ProductDetail['product_type'],
  affiliate_url: '',
  subscription_only: false,
  price_on_request: false,
  license_mode: 'none' as LicenseMode,
  description: '',
  seo_title: '',
  seo_description: '',
  collection_ids: [] as string[],
  tags: [] as string[],
})
const tagDraft = ref('')
const newCollection = ref('')
const creatingCollection = ref(false)
const formSnapshot = ref('')

const variantEdits = reactive<Record<string, VariantForm>>({})
const variantSnapshots = reactive<Record<string, string>>({})
const invalidMoney = reactive<Record<string, boolean>>({})

function blankVariant(): VariantForm {
  return {
    sku: '',
    title: '',
    price: 9990,
    compare: null,
    cost: null,
    gtin: '',
    external_id: '',
    stock: 10,
    weight_grams: 300,
    length_cm: 20,
    width_cm: 15,
    height_cm: 5,
  }
}
const newVariant = reactive<VariantForm>(blankVariant())

watch(error, (value) => {
  if (value) window.scrollTo({ top: 0, behavior: 'smooth' })
})

function setMoneyInvalid(key: string, value: boolean) {
  if (value) invalidMoney[key] = true
  else delete invalidMoney[key]
}

// ---- dirty tracking -------------------------------------------------------

const generalDirty = computed(
  () => Boolean(product.value) && JSON.stringify(form) !== formSnapshot.value,
)

function variantDirty(id: string): boolean {
  const edit = variantEdits[id]
  return Boolean(edit) && JSON.stringify(edit) !== variantSnapshots[id]
}

const newVariantDirty = computed(() => Boolean(newVariant.sku || newVariant.title))

const variantsDirty = computed(
  () => newVariantDirty.value || Object.keys(variantEdits).some((id) => variantDirty(id)),
)

const anyDirty = computed(() => generalDirty.value || variantsDirty.value)

// Panels stay mounted (v-show), so switching tabs never loses edits.
function selectTab(tab: Tab) {
  activeTab.value = tab
}

const tabs = computed<{ key: Tab; label: string; dirty?: boolean }[]>(() => [
  { key: 'general', label: t('pe.tabGeneral'), dirty: tabDirty('general') },
  ...(product.value?.product_type === 'affiliate' ? [] : [
    { key: 'variants' as const, label: t('pe.tabVariants', { count: product.value?.variants.length ?? 0 }), dirty: variantsDirty.value },
    { key: 'fiscal' as const, label: t('pe.tabFiscal'), dirty: tabDirty('fiscal') },
  ]),
  { key: 'media', label: t('pe.tabMedia', { count: product.value?.images.length ?? 0 }) },
  ...(product.value?.product_type === 'digital' ? [{ key: 'files' as Tab, label: t('files.tab') }] : []),
  { key: 'history', label: t('pe.tabHistory') },
])

const FISCAL_FIELDS = ['ncm', 'origin_code', 'external_id'] as const

function tabDirty(tab: 'general' | 'fiscal'): boolean {
  if (!generalDirty.value) return false
  const saved = JSON.parse(formSnapshot.value)
  return (Object.keys(form) as (keyof typeof form)[]).some(
    (key) =>
      (FISCAL_FIELDS as readonly string[]).includes(key) === (tab === 'fiscal') &&
      JSON.stringify(form[key]) !== JSON.stringify(saved[key]),
  )
}

const dirtyVariantIds = computed(() => Object.keys(variantEdits).filter((id) => variantDirty(id)))
const showSaveBar = computed(() => generalDirty.value || variantsDirty.value)

async function saveAll() {
  if (generalDirty.value && !(await saveProduct())) return
  for (const id of [...dirtyVariantIds.value]) {
    if (!(await saveVariant(id))) return
  }
  if (newVariantDirty.value) await addVariant()
}

async function discardAll() {
  if (!await confirmDanger(t('pe.confirmDiscard'))) return
  resetGeneral()
  resetVariants()
  clear()
}

onBeforeRouteLeave(async () => {
  if (anyDirty.value && !await confirmDanger(t('ax.unsaved'))) return false
  return true
})

function onBeforeUnload(event: BeforeUnloadEvent) {
  if (!anyDirty.value) return
  event.preventDefault()
  event.returnValue = ''
}

// ---- hydration ------------------------------------------------------------

function resetGeneral() {
  const p = product.value
  if (!p) return
  form.title = p.title
  form.slug = p.slug
  form.manufacturer_id = p.manufacturer_id || ''
  form.ncm = p.ncm || ''
  form.origin_code = p.origin_code || ''
  form.external_id = p.external_id || ''
  form.status = p.status
  form.product_type = p.product_type
  form.affiliate_url = p.affiliate_url ?? ''
  form.subscription_only = p.subscription_only
  form.price_on_request = p.price_on_request
  form.license_mode = p.license_mode || 'none'
  form.description = p.description || ''
  form.seo_title = p.seo_title || ''
  form.seo_description = p.seo_description || ''
  form.collection_ids = [...p.collection_ids]
  form.tags = (p.tags ?? []).map((tag) => tag.name)
  tagDraft.value = ''
  formSnapshot.value = JSON.stringify(form)
}

function hydrateVariant(v: VariantDto) {
  variantEdits[v.id] = {
    sku: v.sku,
    title: v.title,
    price: v.price_cents,
    compare: v.compare_at_price_cents || null,
    cost: v.cost_cents ?? null,
    gtin: v.gtin || '',
    external_id: v.external_id || '',
    stock: v.stock_quantity,
    weight_grams: v.weight_grams,
    length_cm: v.length_cm,
    width_cm: v.width_cm,
    height_cm: v.height_cm,
  }
  variantSnapshots[v.id] = JSON.stringify(variantEdits[v.id])
  setMoneyInvalid(`${v.id}:price`, false)
  setMoneyInvalid(`${v.id}:compare`, false)
  setMoneyInvalid(`${v.id}:cost`, false)
}

function resetVariants() {
  for (const v of product.value?.variants ?? []) hydrateVariant(v)
  Object.assign(newVariant, blankVariant())
  setMoneyInvalid('new:price', false)
  setMoneyInvalid('new:compare', false)
  setMoneyInvalid('new:cost', false)
}

/** Reload the product without touching forms the user may be editing. */
async function refreshProduct(hydrateIds: string[] = []) {
  if (!product.value) return
  const p = await apiRequest<ProductDetail>(`/api/v1/admin/products/${product.value.id}`)
  product.value = p
  const ids = new Set(p.variants.map((v) => v.id))
  for (const id of Object.keys(variantEdits)) {
    if (!ids.has(id)) {
      delete variantEdits[id]
      delete variantSnapshots[id]
    }
  }
  for (const v of p.variants) {
    if (!variantEdits[v.id] || hydrateIds.includes(v.id)) hydrateVariant(v)
  }
}

async function loadData() {
  loading.value = true
  clear()
  try {
    const id = String(route.params.id)
    const [p, cols, mfgs] = await Promise.all([
      apiRequest<ProductDetail>(`/api/v1/admin/products/${id}`),
      apiRequest<CollectionModel[]>('/api/v1/admin/collections'),
      apiRequest<ManufacturerModel[]>('/api/v1/admin/manufacturers'),
    ])
    product.value = p
    allCollections.value = cols
    allManufacturers.value = mfgs
    resetGeneral()
    for (const v of p.variants) hydrateVariant(v)
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function createManufacturerInline() {
  const name = inlineMfgName.value.trim()
  if (!name) return
  creatingMfg.value = true
  clear()
  try {
    const created = await apiRequest<ManufacturerModel>('/api/v1/admin/manufacturers', {
      method: 'POST',
      body: JSON.stringify({ name }),
    })
    allManufacturers.value = [...allManufacturers.value, created].sort((a, b) =>
      a.name.localeCompare(b.name),
    )
    form.manufacturer_id = created.id
    inlineMfgName.value = ''
    showInlineMfg.value = false
    showSuccess(t('mfg.created'))
  } catch (err) {
    showError(err)
  } finally {
    creatingMfg.value = false
  }
}

// Accepts one tag or a pasted comma separated list.
function addTags() {
  for (const raw of tagDraft.value.split(',')) {
    const name = raw.trim().slice(0, 60)
    const known = form.tags.some((tag) => tag.toLowerCase() === name.toLowerCase())
    if (name && !known && form.tags.length < 20) form.tags.push(name)
  }
  tagDraft.value = ''
}

async function createCollection() {
  const name = newCollection.value.trim()
  if (!name || creatingCollection.value) return
  creatingCollection.value = true
  clear()
  try {
    const created = await apiRequest<CollectionModel>('/api/v1/admin/collections', {
      method: 'POST',
      body: JSON.stringify({ name, position: allCollections.value.length }),
    })
    allCollections.value = [...allCollections.value, created]
    form.collection_ids.push(created.id)
    newCollection.value = ''
    showSuccess(t('pe.collectionAdded'))
  } catch (err) {
    showError(err)
  } finally {
    creatingCollection.value = false
  }
}

function toggleCollection(id: string) {
  const idx = form.collection_ids.indexOf(id)
  if (idx >= 0) form.collection_ids.splice(idx, 1)
  else form.collection_ids.push(id)
}

// ---- actions --------------------------------------------------------------

async function saveProduct(): Promise<boolean> {
  if (!product.value) return false
  clear()
  // Required fields may sit on a hidden tab, where the browser cannot point at them.
  if (!form.title.trim() || !form.slug.trim()) {
    activeTab.value = 'general'
    showError(t('pe.requiredFields'))
    return false
  }
  if (form.product_type === 'affiliate') {
    if (!/^https?:\/\/\S+$/.test(form.affiliate_url.trim())) {
      activeTab.value = 'general'
      showError(t('pe.affiliateUrlRequired'))
      return false
    }
    if (newVariantDirty.value) {
      activeTab.value = 'variants'
      showError(t('pe.affiliatePendingSku'))
      return false
    }
  }
  saving.value = true
  try {
    const updated = await apiRequest<ProductDetail>(`/api/v1/admin/products/${product.value.id}`, {
      method: 'PUT',
      body: JSON.stringify({
        title: form.title,
        slug: form.slug,
        manufacturer_id: form.manufacturer_id || null,
        ncm: form.ncm,
        origin_code: form.origin_code,
        external_id: form.external_id,
        status: form.status,
        product_type: form.product_type,
        affiliate_url: form.product_type === 'affiliate' ? form.affiliate_url.trim() : undefined,
        subscription_only: form.product_type === 'digital' && form.subscription_only,
        price_on_request: form.price_on_request,
        license_mode: form.product_type === 'digital' ? form.license_mode : 'none',
        description: form.description,
        seo_title: form.seo_title,
        seo_description: form.seo_description,
        collection_ids: form.collection_ids,
        tags: form.tags,
      }),
    })
    product.value = updated
    resetGeneral()
    if (!tabs.value.some((tab) => tab.key === activeTab.value)) activeTab.value = 'general'
    historyRef.value?.reload()
    showSuccess(t('pe.saved'))
    return true
  } catch (err) {
    showError(err)
    return false
  } finally {
    saving.value = false
  }
}

function variantPayload(v: VariantForm) {
  return {
    sku: v.sku,
    title: v.title,
    price_cents: v.price ?? 0,
    cost_cents: v.cost,
    gtin: v.gtin,
    external_id: v.external_id,
    stock_quantity: Number(v.stock),
    weight_grams: Number(v.weight_grams),
    length_cm: Number(v.length_cm),
    width_cm: Number(v.width_cm),
    height_cm: Number(v.height_cm),
  }
}

async function saveVariant(variantId: string): Promise<boolean> {
  if (!product.value) return false
  const v = variantEdits[variantId]
  if (!v) return false
  clear()
  if (
    invalidMoney[`${variantId}:price`] ||
    invalidMoney[`${variantId}:compare`] ||
    invalidMoney[`${variantId}:cost`] ||
    v.price === null ||
    !v.sku.trim() ||
    !v.title.trim()
  ) {
    activeTab.value = 'variants'
    showError(t('pe.fixErrors'))
    return false
  }
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/variants/${variantId}`, {
      method: 'PUT',
      body: JSON.stringify({ ...variantPayload(v), compare_at_price_cents: v.compare ?? 0 }),
    })
    await refreshProduct([variantId])
    historyRef.value?.reload()
    showSuccess(t('pe.skuSaved', { sku: v.sku }))
    return true
  } catch (err) {
    showError(err)
    return false
  }
}

async function addVariant(): Promise<boolean> {
  if (!product.value) return false
  clear()
  if (
    invalidMoney['new:price'] ||
    invalidMoney['new:compare'] ||
    invalidMoney['new:cost'] ||
    newVariant.price === null
  ) {
    showError(t('pe.fixErrors'))
    return false
  }
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/variants`, {
      method: 'POST',
      body: JSON.stringify({ ...variantPayload(newVariant), compare_at_price_cents: newVariant.compare }),
    })
    newVariant.sku = ''
    newVariant.title = ''
    newVariant.compare = null
    newVariant.cost = null
    newVariant.gtin = ''
    newVariant.external_id = ''
    await refreshProduct()
    historyRef.value?.reload()
    showSuccess(t('pe.skuCreated'))
    return true
  } catch (err) {
    showError(err)
    return false
  }
}

async function deleteVariant(variantId: string) {
  if (!product.value || !await confirmDanger(t('pe.confirmSkuDelete'))) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/variants/${variantId}`, {
      method: 'DELETE',
    })
    await refreshProduct()
    historyRef.value?.reload()
    showSuccess(t('pe.skuDeleted'))
  } catch (err) {
    showError(err)
  }
}

async function handleMediaSelected(asset: MediaAsset) {
  const target = pickerTarget.value
  pickerTarget.value = null
  if (!product.value || !target) return
  clear()
  try {
    if (target.kind === 'product') {
      await apiRequest(`/api/v1/admin/products/${product.value.id}/images/attach`, {
        method: 'POST',
        body: JSON.stringify({
          media_id: asset.id,
          position: product.value.images.length,
        }),
      })
      await refreshProduct()
      showSuccess(t('pe.photoLinked'))
    } else {
      await apiRequest(
        `/api/v1/admin/products/${product.value.id}/variants/${target.variantId}`,
        {
          method: 'PUT',
          body: JSON.stringify({ image_url: asset.url }),
        },
      )
      await refreshProduct()
      showSuccess(t('pe.variantPhotoSet'))
    }
  } catch (err) {
    showError(err)
  }
}

async function clearVariantImage(variantId: string) {
  if (!product.value) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/variants/${variantId}`, {
      method: 'PUT',
      body: JSON.stringify({ image_url: '' }),
    })
    await refreshProduct()
    showSuccess(t('pe.variantPhotoCleared'))
  } catch (err) {
    showError(err)
  }
}

async function moveImage(index: number, delta: number) {
  if (!product.value) return
  const target = index + delta
  if (target < 0 || target >= product.value.images.length) return
  const ids = product.value.images.map((i) => i.id)
  const [moved] = ids.splice(index, 1)
  ids.splice(target, 0, moved)
  clear()
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/images/reorder`, {
      method: 'PUT',
      body: JSON.stringify({ image_ids: ids }),
    })
    await refreshProduct()
  } catch (err) {
    showError(err)
  }
}

async function deleteImage(imageId: string) {
  if (!product.value) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/products/${product.value.id}/images/${imageId}`, {
      method: 'DELETE',
    })
    await refreshProduct()
    showSuccess(t('pe.photoDeleted'))
  } catch (err) {
    showError(err)
  }
}

async function openPreview() {
  if (!product.value) return
  // Open first so the browser does not block the pop-up after the request.
  const win = window.open('', '_blank')
  try {
    const res = await apiRequest<{ path: string }>(
      `/api/v1/admin/products/${product.value.id}/preview-link`,
      { method: 'POST' },
    )
    if (win) win.location.href = res.path
  } catch (err) {
    win?.close()
    error.value = err instanceof Error ? err.message : String(err)
  }
}

async function deleteProduct() {
  if (!product.value) return
  clear()
  try {
    const result = await deleteOrArchiveProduct(product.value)
    if (result.outcome === 'deleted') {
      // The product is gone: leaving must not ask about unsaved edits.
      resetGeneral()
      resetVariants()
      router.push('/products')
    } else if (result.outcome === 'archived' && result.product) {
      const hadEdits = generalDirty.value
      product.value = result.product
      if (hadEdits) form.status = 'archived'
      else resetGeneral()
      showSuccess(t('prod.archived'))
    }
  } catch (err) {
    showError(err)
  }
}

onMounted(() => {
  window.addEventListener('beforeunload', onBeforeUnload)
  loadData()
})
onBeforeUnmount(() => window.removeEventListener('beforeunload', onBeforeUnload))
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="ob-row" style="margin-bottom: 10px">
          <router-link to="/products" class="btn btn--ghost btn--sm" style="padding-left: 0">
            {{ t('common.back') }}
          </router-link>
          <span class="label">{{ t('pe.eyebrow') }}</span>
        </div>
        <h1 class="display display--md">{{ product ? product.title : '...' }}</h1>
      </div>

      <div v-if="product" class="ob-row">
        <span v-if="anyDirty" class="tag tag--primary">{{ t('ax.unsavedBadge') }}</span>
        <span class="status" :class="{ 'status--on': product.status === 'active' }">
          {{ statusLabel(product.status) }}
        </span>
        <button type="button" class="btn btn--sm" @click="openPreview">
          {{ t('pe.preview') }}
        </button>
        <button type="button" class="btn btn--ghost btn--sm" @click="deleteProduct">
          {{ t('common.delete') }}
        </button>
      </div>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <div class="tabs" role="tablist">
      <button
        v-for="tab in tabs"
        :id="`pe-tab-${tab.key}`"
        :key="tab.key"
        type="button"
        role="tab"
        class="tab"
        aria-controls="pe-panel"
        :aria-selected="activeTab === tab.key"
        @click="selectTab(tab.key)"
      >
        {{ tab.label }}<span v-if="tab.dirty" class="tab-dot" :title="t('ax.unsavedBadge')"></span>
      </button>
    </div>

    <div v-if="loading" class="card">
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <div v-else-if="product" id="pe-panel" role="tabpanel" :aria-labelledby="`pe-tab-${activeTab}`">
      <!-- General, SEO and collections -->
      <form
        v-show="activeTab === 'general' || activeTab === 'fiscal'"
        class="bento"
        novalidate
        @submit.prevent="saveProduct"
      >
        <section v-show="activeTab === 'general'" class="card col-8" style="display: grid; gap: 18px">
          <div class="card__head"><span>{{ t('pe.cardData') }}</span></div>

          <div class="ob-grid-2">
            <div class="field-wrap">
              <label class="label" for="pe-title">{{ t('prod.fieldTitle') }}</label>
              <input id="pe-title" v-model="form.title" required class="field" />
            </div>
            <div class="field-wrap">
              <label class="label" for="pe-slug">{{ t('pe.fSlug') }}</label>
              <input id="pe-slug" v-model="form.slug" required class="field mono" />
            </div>
          </div>

          <div class="ob-grid-2">
            <div class="field-wrap">
              <label class="label" for="pe-manufacturer">{{ t('pe.fManufacturer') }}</label>
              <div class="mfg-select-row">
                <select id="pe-manufacturer" v-model="form.manufacturer_id" class="field">
                  <option value="">{{ t('pe.noManufacturer') }}</option>
                  <option v-for="m in allManufacturers" :key="m.id" :value="m.id">{{ m.name }}</option>
                </select>
                <button
                  type="button"
                  class="btn"
                  @click="showInlineMfg = !showInlineMfg"
                >
                  {{ t('pe.newManufacturerBtn') }}
                </button>
              </div>
              <div v-if="showInlineMfg" class="mfg-inline-row">
                <input
                  v-model="inlineMfgName"
                  class="field"
                  :placeholder="t('pe.newManufacturerPh')"
                  @keydown.enter.prevent="createManufacturerInline"
                />
                <button
                  type="button"
                  class="btn btn--primary"
                  :disabled="creatingMfg || !inlineMfgName.trim()"
                  @click="createManufacturerInline"
                >
                  {{ t('common.save') }}
                </button>
                <button type="button" class="btn btn--ghost" @click="showInlineMfg = false">
                  {{ t('common.cancel') }}
                </button>
              </div>
            </div>
            <div class="field-wrap">
              <label class="label" for="pe-status">{{ t('prod.fieldStatus') }}</label>
              <select id="pe-status" v-model="form.status" class="field">
                <option value="active">{{ statusLabel('active') }}</option>
                <option value="draft">{{ statusLabel('draft') }}</option>
                <option value="archived">{{ statusLabel('archived') }}</option>
              </select>
            </div>
            <div class="field-wrap">
              <label class="label" for="pe-type">{{ t('files.fieldType') }}</label>
              <select id="pe-type" v-model="form.product_type" class="field">
                <option value="physical">{{ t('files.typePhysical') }}</option>
                <option value="digital">{{ t('files.typeDigital') }}</option>
                <option value="affiliate">{{ t('files.typeAffiliate') }}</option>
              </select>
              <span v-if="form.product_type !== 'affiliate'" class="muted" style="font-size: 12px">{{ t('files.typeHint') }}</span>
              <template v-if="form.product_type === 'digital'">
                <label class="ob-row" style="gap: 10px; margin-top: 8px">
                  <input v-model="form.subscription_only" type="checkbox" />
                  <span>{{ t('pe.subscriptionOnly') }}</span>
                </label>
                <span class="muted" style="font-size: 12px">
                  {{ t('pe.subscriptionOnlyHint') }}
                  <router-link to="/subscriptions" style="color: inherit">{{ t('nav.subscriptions') }}</router-link>
                </span>
                <div class="field-wrap" style="margin-top: 12px">
                  <label class="label" for="pe-license-mode">{{ t('lic.modeLabel') }}</label>
                  <select id="pe-license-mode" v-model="form.license_mode" class="field">
                    <option value="none">{{ t('lic.modeNone') }}</option>
                    <option value="generated">{{ t('lic.modeGenerated') }}</option>
                    <option value="list">{{ t('lic.modeList') }}</option>
                  </select>
                  <span class="muted" style="font-size: 12px">{{ t('lic.modeHint') }}</span>
                </div>
                <ProductLicenseKeys
                  v-if="product && form.license_mode === 'list'"
                  :product-id="product.id"
                />
              </template>
            </div>
          </div>

          <div v-if="form.product_type === 'affiliate'" class="field-wrap">
            <label class="label" for="pe-affiliate-url">{{ t('pe.affiliateUrl') }}</label>
            <input id="pe-affiliate-url" v-model.trim="form.affiliate_url" type="url" maxlength="2048" required class="field" placeholder="https://" aria-describedby="pe-affiliate-url-hint" />
            <span id="pe-affiliate-url-hint" class="muted">{{ t('pe.affiliateUrlHint') }}</span>
          </div>

          <div class="field-wrap">
            <label class="label" for="pe-desc">{{ t('pe.fDesc') }}</label>
            <textarea id="pe-desc" v-model="form.description" rows="4" class="field field--area"></textarea>
          </div>

          <div v-if="form.product_type !== 'affiliate'" class="field-wrap">
            <label class="ob-row" style="gap: 8px; font-size: 14px">
              <input v-model="form.price_on_request" type="checkbox" />
              {{ t('pe.priceOnRequest') }}
            </label>
            <p class="muted" style="margin: 0; font-size: 13px">{{ t('pe.priceOnRequestHint') }}</p>
          </div>

          <div class="ob-grid-2 ob-divider">
            <div class="field-wrap">
              <label class="label" for="pe-seo-title">{{ t('pe.fSeoTitle') }}</label>
              <input id="pe-seo-title" v-model="form.seo_title" class="field" />
            </div>
            <div class="field-wrap">
              <label class="label" for="pe-seo-desc">{{ t('pe.fSeoDesc') }}</label>
              <input id="pe-seo-desc" v-model="form.seo_description" class="field" />
            </div>
          </div>
        </section>

        <section v-show="activeTab === 'general'" class="card col-4" style="display: flex; flex-direction: column; gap: 14px">
          <div class="card__head"><span>{{ t('pe.cardCollections') }}</span></div>
          <p v-if="allCollections.length === 0" class="muted" style="font-size: 13px">
            {{ t('pe.noCollections') }}
            <router-link to="/collections" style="color: var(--color-white)">{{ t('nav.collections') }}</router-link>
          </p>
          <div v-else class="ob-row" style="flex-direction: column; align-items: stretch; gap: 8px">
            <button
              v-for="col in allCollections"
              :key="col.id"
              type="button"
              class="btn btn--sm"
              :class="{ 'btn--primary': form.collection_ids.includes(col.id) }"
              style="justify-content: space-between"
              :aria-pressed="form.collection_ids.includes(col.id)"
              :aria-label="t('pe.toggleCollection', { name: col.name })"
              @click="toggleCollection(col.id)"
            >
              <span>{{ col.name }}</span>
              <span class="mono" aria-hidden="true">{{ form.collection_ids.includes(col.id) ? '✓' : '+' }}</span>
            </button>
          </div>
          <div class="ob-row" style="gap: 8px">
            <input
              v-model="newCollection"
              class="field field--sm"
              style="flex: 1; min-width: 0"
              :placeholder="t('pe.newCollection')"
              :aria-label="t('pe.newCollection')"
              @keydown.enter.prevent="createCollection"
            />
            <button type="button" class="btn btn--sm" :disabled="!newCollection.trim() || creatingCollection" @click="createCollection">
              {{ t('pe.add') }}
            </button>
          </div>

          <div class="field-wrap" style="border-top: 1px solid var(--color-hairline); padding-top: 14px">
            <label class="label" for="pe-tags">{{ t('pe.fTags') }}</label>
            <ul v-if="form.tags.length" style="display: flex; flex-wrap: wrap; gap: 8px; list-style: none; margin: 0; padding: 0">
              <li v-for="(tag, i) in form.tags" :key="tag">
                <button type="button" class="btn btn--sm" :aria-label="t('pe.removeTag', { name: tag })" @click="form.tags.splice(i, 1)">
                  <span>{{ tag }}</span>
                  <span class="mono" aria-hidden="true">×</span>
                </button>
              </li>
            </ul>
            <div class="ob-row" style="gap: 8px">
              <input
                id="pe-tags"
                v-model="tagDraft"
                class="field field--sm"
                style="flex: 1; min-width: 0"
                :placeholder="t('pe.tagsHint')"
                @keydown.enter.prevent="addTags"
                @keydown="$event.key === ',' && ($event.preventDefault(), addTags())"
                @blur="addTags"
              />
              <button type="button" class="btn btn--sm" :disabled="!tagDraft.trim()" @click="addTags">{{ t('pe.add') }}</button>
            </div>
          </div>
        </section>

        <section v-show="activeTab === 'fiscal'" class="card col-12" style="display: grid; gap: 18px">
          <div class="card__head"><span>{{ t('pe.tabFiscal') }}</span></div>
          <div class="ob-grid-2">
            <div class="field-wrap">
              <label class="label" for="pe-ncm">{{ t('pe.fNcm') }}</label>
              <input id="pe-ncm" v-model="form.ncm" placeholder="84713012" maxlength="10" class="field mono" />
            </div>
            <div class="field-wrap">
              <label class="label" for="pe-origin">{{ t('pe.fOriginCode') }}</label>
              <input id="pe-origin" v-model="form.origin_code" placeholder="0" maxlength="16" class="field mono" />
            </div>
          </div>

          <div class="field-wrap">
            <label class="label" for="pe-ext-id">{{ t('pe.fExternalId') }}</label>
            <input id="pe-ext-id" v-model="form.external_id" :placeholder="t('pe.optional')" maxlength="120" class="field mono" />
          </div>
        </section>
        <button type="submit" hidden></button>
      </form>

      <!-- Variants / SKUs -->
      <div v-show="activeTab === 'variants'" class="ob-page">
        <section v-for="v in product.variants" :key="v.id" class="card" style="display: grid; gap: 16px">
          <div class="card__head">
            <div class="ob-row">
              <div v-if="v.image_url" class="thumb-wrap">
                <img :src="v.image_url" alt="" class="ob-thumb" style="width: 44px; height: 44px" />
                <button
                  type="button"
                  class="thumb-remove"
                  :title="t('pe.removeVariantPhoto')"
                  :aria-label="t('pe.removeVariantPhoto')"
                  @click="clearVariantImage(v.id)"
                >
                  <span aria-hidden="true">×</span>
                </button>
              </div>
              <span class="mono" style="color: var(--color-white)">{{ v.sku }}</span>
              <span class="tag">{{ formatCents(v.price_cents) }}</span>
              <span v-if="v.compare_at_price_cents" class="muted" style="text-decoration: line-through; font-size: 13px">
                {{ formatCents(v.compare_at_price_cents) }}
              </span>
              <span v-if="v.cost_cents !== null && v.cost_cents !== undefined" class="muted mono" style="font-size: 12px">
                {{ t('pe.fCost') }}: {{ formatCents(v.cost_cents) }}
              </span>
              <span v-if="variantDirty(v.id)" class="tag tag--primary">{{ t('ax.unsavedBadge') }}</span>
            </div>
            <div class="ob-row">
              <span class="label">{{ t('pe.stockLine', { avail: v.available_stock, res: v.reserved_quantity }) }}</span>
              <button
                type="button"
                class="btn btn--sm"
                @click="pickerTarget = { kind: 'variant', variantId: v.id }"
              >
                {{ v.image_url ? t('pe.changePhoto') : t('pe.addSkuPhoto') }}
              </button>
              <button type="button" class="btn btn--ghost btn--sm" @click="deleteVariant(v.id)">
                {{ t('pe.deleteSku') }}
              </button>
            </div>
          </div>

          <form v-if="variantEdits[v.id]" style="display: grid; gap: 12px" @submit.prevent="saveVariant(v.id)">
            <div class="ob-grid-5">
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-sku`">{{ t('pe.fSku') }}</label>
                <input :id="`v-${v.id}-sku`" v-model="variantEdits[v.id].sku" required class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-title`">{{ t('prod.fieldTitle') }}</label>
                <input :id="`v-${v.id}-title`" v-model="variantEdits[v.id].title" required class="field" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-price`">{{ t('pe.fPrice') }}</label>
                <MoneyInput
                  :id="`v-${v.id}-price`"
                  v-model="variantEdits[v.id].price"
                  required
                  @invalid="setMoneyInvalid(`${v.id}:price`, $event)"
                />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-compare`">{{ t('pe.fCompare') }}</label>
                <MoneyInput
                  :id="`v-${v.id}-compare`"
                  v-model="variantEdits[v.id].compare"
                  :placeholder="t('pe.optional')"
                  @invalid="setMoneyInvalid(`${v.id}:compare`, $event)"
                />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-stock`">{{ t('pe.fStock') }}</label>
                <input :id="`v-${v.id}-stock`" v-model.number="variantEdits[v.id].stock" type="number" min="0" required class="field mono" />
              </div>
            </div>

            <div class="ob-grid-4">
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-cost`">{{ t('pe.fCost') }}</label>
                <MoneyInput
                  :id="`v-${v.id}-cost`"
                  v-model="variantEdits[v.id].cost"
                  :placeholder="t('pe.optional')"
                  @invalid="setMoneyInvalid(`${v.id}:cost`, $event)"
                />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-gtin`">{{ t('pe.fGtin') }}</label>
                <input :id="`v-${v.id}-gtin`" v-model="variantEdits[v.id].gtin" :placeholder="t('pe.optional')" maxlength="14" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-ext`">{{ t('pe.fExternalId') }}</label>
                <input :id="`v-${v.id}-ext`" v-model="variantEdits[v.id].external_id" :placeholder="t('pe.optional')" maxlength="120" class="field mono" />
              </div>
            </div>

            <div class="ob-grid-5" style="align-items: end">
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-weight`">{{ t('pe.fWeight') }}</label>
                <input :id="`v-${v.id}-weight`" v-model.number="variantEdits[v.id].weight_grams" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-length`">{{ t('pe.fLength') }}</label>
                <input :id="`v-${v.id}-length`" v-model.number="variantEdits[v.id].length_cm" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-width`">{{ t('pe.fWidth') }}</label>
                <input :id="`v-${v.id}-width`" v-model.number="variantEdits[v.id].width_cm" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" :for="`v-${v.id}-height`">{{ t('pe.fHeight') }}</label>
                <input :id="`v-${v.id}-height`" v-model.number="variantEdits[v.id].height_cm" type="number" min="0" class="field mono" />
              </div>
              <button type="submit" class="btn">{{ t('pe.saveSku') }}</button>
            </div>
          </form>
        </section>

        <section class="card">
          <div class="card__head"><span>{{ t('pe.addSkuCard') }}</span></div>
          <form style="display: grid; gap: 12px" @submit.prevent="addVariant">
            <div class="ob-grid-5">
              <div class="field-wrap">
                <label class="label" for="nv-sku">{{ t('pe.fSku') }}</label>
                <input id="nv-sku" v-model="newVariant.sku" required placeholder="OXID-G" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-title">{{ t('prod.fieldTitle') }}</label>
                <input id="nv-title" v-model="newVariant.title" required class="field" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-price">{{ t('pe.fPrice') }}</label>
                <MoneyInput id="nv-price" v-model="newVariant.price" required @invalid="setMoneyInvalid('new:price', $event)" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-compare">{{ t('pe.fCompare') }}</label>
                <MoneyInput
                  id="nv-compare"
                  v-model="newVariant.compare"
                  :placeholder="t('pe.optional')"
                  @invalid="setMoneyInvalid('new:compare', $event)"
                />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-stock">{{ t('pe.fStock') }}</label>
                <input id="nv-stock" v-model.number="newVariant.stock" type="number" min="0" required class="field mono" />
              </div>
            </div>
            <div class="ob-grid-4">
              <div class="field-wrap">
                <label class="label" for="nv-cost">{{ t('pe.fCost') }}</label>
                <MoneyInput
                  id="nv-cost"
                  v-model="newVariant.cost"
                  :placeholder="t('pe.optional')"
                  @invalid="setMoneyInvalid('new:cost', $event)"
                />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-gtin">{{ t('pe.fGtin') }}</label>
                <input id="nv-gtin" v-model="newVariant.gtin" :placeholder="t('pe.optional')" maxlength="14" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-ext">{{ t('pe.fExternalId') }}</label>
                <input id="nv-ext" v-model="newVariant.external_id" :placeholder="t('pe.optional')" maxlength="120" class="field mono" />
              </div>
            </div>
            <div class="ob-grid-5" style="align-items: end">
              <div class="field-wrap">
                <label class="label" for="nv-weight">{{ t('pe.fWeight') }}</label>
                <input id="nv-weight" v-model.number="newVariant.weight_grams" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-length">{{ t('pe.fLength') }}</label>
                <input id="nv-length" v-model.number="newVariant.length_cm" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-width">{{ t('pe.fWidth') }}</label>
                <input id="nv-width" v-model.number="newVariant.width_cm" type="number" min="0" class="field mono" />
              </div>
              <div class="field-wrap">
                <label class="label" for="nv-height">{{ t('pe.fHeight') }}</label>
                <input id="nv-height" v-model.number="newVariant.height_cm" type="number" min="0" class="field mono" />
              </div>
              <button type="submit" class="btn btn--primary">{{ t('prod.addSku') }}</button>
            </div>
          </form>
        </section>
      </div>

      <!-- Photos -->
      <div v-show="activeTab === 'media'" class="ob-page">
        <div class="ob-row" style="justify-content: space-between">
          <span class="muted">{{ t('pe.coverHint') }}</span>
          <button type="button" class="btn btn--primary" @click="pickerTarget = { kind: 'product' }">
            {{ t('pe.addGalleryPhoto') }}
          </button>
        </div>

        <section v-if="product.images.length === 0" class="card ob-ma">
          <span class="label">{{ t('pe.noPhotos') }}</span>
        </section>

        <div v-else class="bento">
          <article
            v-for="(img, idx) in product.images"
            :key="img.id"
            class="card col-4"
            style="padding: 16px; display: grid; gap: 12px"
          >
            <div style="aspect-ratio: 4 / 3; overflow: hidden; border: 1px solid var(--color-hairline); background: var(--color-surface2)">
              <img :src="img.url" alt="" style="width: 100%; height: 100%; object-fit: cover" />
            </div>
            <div class="ob-row" style="justify-content: space-between">
              <span class="tag" :class="{ 'tag--primary': idx === 0 }">
                {{ idx === 0 ? t('pe.cover') : `#${idx + 1}` }}
              </span>
              <div class="ob-row" style="gap: 6px">
                <button
                  type="button"
                  class="btn btn--sm"
                  :disabled="idx === 0"
                  :aria-label="t('pe.movePhotoBack', { n: idx + 1 })"
                  @click="moveImage(idx, -1)"
                >
                  <span aria-hidden="true">←</span>
                </button>
                <button
                  type="button"
                  class="btn btn--sm"
                  :disabled="idx === product.images.length - 1"
                  :aria-label="t('pe.movePhotoForward', { n: idx + 1 })"
                  @click="moveImage(idx, 1)"
                >
                  <span aria-hidden="true">→</span>
                </button>
                <button
                  type="button"
                  class="btn btn--ghost btn--sm"
                  :aria-label="t('pe.removePhoto', { n: idx + 1 })"
                  @click="deleteImage(img.id)"
                >
                  <span aria-hidden="true">×</span>
                </button>
              </div>
            </div>
          </article>
        </div>
      </div>

      <div v-if="product.product_type === 'digital'" v-show="activeTab === 'files'" class="ob-page">
        <ProductFiles :product-id="product.id" />
      </div>

      <div v-show="activeTab === 'history'">
        <EntityAuditHistory
          ref="historyRef"
          :entity-ids="auditEntityIds"
          :title="t('audit.productHistory')"
        />
      </div>
    </div>

    <div v-if="product && showSaveBar" class="save-bar" role="region" :aria-label="t('ax.unsavedBadge')">
      <span>{{ t('ax.unsavedBadge') }}</span>
      <div class="ob-row">
        <button type="button" class="btn btn--ghost btn--sm" :disabled="saving" @click="discardAll">
          {{ t('pe.discard') }}
        </button>
        <button type="button" class="btn btn--primary btn--sm" :disabled="saving" @click="saveAll">
          {{ saving ? t('ax.saving') : t('pe.save') }}
        </button>
      </div>
    </div>

    <MediaPickerModal
      v-if="pickerTarget"
      @select="handleMediaSelected"
      @close="pickerTarget = null"
    />
  </div>
</template>

<style scoped>
.tab-dot { display: inline-block; width: 7px; height: 7px; margin-left: 8px; border-radius: 50%; background: var(--color-primary); }
.save-bar { position: sticky; bottom: 16px; z-index: 20; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; background: var(--color-surface2); border: 1px solid var(--color-primary); border-radius: var(--radius-control); box-shadow: 0 8px 24px rgba(0, 0, 0, .45); }
@media (max-width: 640px) { .save-bar { bottom: 80px; } }
.mfg-select-row { display: flex; gap: 8px; align-items: center; }
.mfg-select-row .field { flex: 1; }
.mfg-inline-row { display: flex; gap: 8px; align-items: center; margin-top: 8px; }
.mfg-inline-row .field { flex: 1; }
.thumb-wrap { position: relative; display: inline-block; }
.thumb-remove {
  position: absolute;
  top: -6px;
  right: -6px;
  width: 22px;
  height: 22px;
  border: 1px solid var(--color-hairline-strong);
  background: var(--color-canvas);
  color: var(--color-white);
  font: 12px var(--font-mono);
  cursor: pointer;
  display: grid;
  place-items: center;
}
</style>
