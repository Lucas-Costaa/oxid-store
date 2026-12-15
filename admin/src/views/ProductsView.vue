<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  apiRequest,
  formatCents,
  type ManufacturerModel,
  type Paginated,
  type ProductDetail,
} from '../lib/api'
import { statusLabel, t } from '../lib/i18n'
import { downloadCsv, money } from '../lib/csv'
import { useFeedback } from '../composables/useFeedback'
import { deleteOrArchiveProduct } from '../composables/useProductDelete'
import FeedbackBar from '../components/FeedbackBar.vue'

type Status = 'active' | 'draft' | 'archived'
const TABS: (Status | 'all')[] = ['active', 'draft', 'archived', 'all']

const router = useRouter()
const products = ref<ProductDetail[]>([])
const manufacturers = ref<ManufacturerModel[]>([])
const loading = ref(true)
const { error, feedback, showError, showSuccess, clear } = useFeedback()
const LOW_STOCK = 5
const lowStockOnly = ref(useRoute().query.low_stock === '1')
const tab = ref<Status | 'all'>(lowStockOnly.value ? 'all' : 'active')
const manufacturerFilter = ref('')
const search = ref('')

type SortKey = 'title' | 'manufacturer' | 'price' | 'stock' | 'status'
const sortKey = ref<SortKey>('title')
const sortDir = ref<'asc' | 'desc'>('asc')

function sortBy(key: SortKey) {
  if (sortKey.value === key) sortDir.value = sortDir.value === 'asc' ? 'desc' : 'asc'
  else {
    sortKey.value = key
    sortDir.value = 'asc'
  }
}

function ariaSort(key: SortKey): 'ascending' | 'descending' | 'none' {
  if (sortKey.value !== key) return 'none'
  return sortDir.value === 'asc' ? 'ascending' : 'descending'
}

const newProduct = reactive({
  title: '',
  status: 'active' as Status,
  product_type: 'physical' as ProductDetail['product_type'],
  affiliate_url: '',
})

const count = (status: Status | 'all') =>
  status === 'all' ? products.value.length : products.value.filter((p) => p.status === status).length

const rows = computed(() => {
  const term = search.value.trim().toLowerCase()
  return products.value
    .filter((p) => tab.value === 'all' || p.status === tab.value)
    .filter((p) => !manufacturerFilter.value || p.manufacturer_id === manufacturerFilter.value)
    .filter((p) => !lowStockOnly.value || (p.product_type !== 'affiliate' && p.variants.some((v) => v.available_stock <= LOW_STOCK)))
    .filter((p) => {
      if (!term) return true
      const haystack = [
        p.title,
        p.slug,
        p.brand ?? '',
        p.manufacturer?.name ?? '',
        p.ncm ?? '',
        p.external_id ?? '',
        ...p.variants.flatMap((v) => [v.sku, v.gtin ?? '', v.external_id ?? '']),
      ]
      return haystack.some((text) => text.toLowerCase().includes(term))
    })
    .map((p) => {
      const prices = p.product_type === 'affiliate' ? [] : p.variants.map((v) => v.price_cents)
      return {
        product: p,
        manufacturerName: p.manufacturer?.name || p.brand || '',
        image: p.images[0]?.url || p.variants.find((v) => v.image_url)?.image_url,
        price: prices.length ? Math.min(...prices) : null,
        hasRange: new Set(prices).size > 1,
        stock: p.product_type === 'affiliate' ? null : p.variants.reduce((sum, v) => sum + v.available_stock, 0),
      }
    })
    .sort((a, b) => {
      const dir = sortDir.value === 'asc' ? 1 : -1
      switch (sortKey.value) {
        case 'manufacturer':
          return a.manufacturerName.localeCompare(b.manufacturerName) * dir
        case 'price':
          // Products without variants always sink to the bottom.
          if (a.price === null || b.price === null) return a.price === b.price ? 0 : a.price === null ? 1 : -1
          return (a.price - b.price) * dir
        case 'stock':
          if (a.stock === null || b.stock === null) return a.stock === b.stock ? 0 : a.stock === null ? 1 : -1
          return (a.stock - b.stock) * dir
        case 'status':
          return statusLabel(a.product.status).localeCompare(statusLabel(b.product.status)) * dir
        default:
          return a.product.title.localeCompare(b.product.title) * dir
      }
    })
})

const exporting = ref(false)
/** One line per variant of what the screen is showing. */
function exportCsv() {
  downloadCsv(
    'products',
    ['prod.fieldTitle', 'csv.variant', 'csv.sku', 'prod.fieldStatus', 'prod.colManufacturer', 'csv.price', 'csv.cost', 'csv.stock', 'csv.available', 'csv.gtin', 'csv.ncm', 'csv.externalId'].map((k) => t(k)),
    rows.value.flatMap(({ product, manufacturerName }) =>
      (product.variants.length ? product.variants : [null]).map((v) => [
        product.title,
        v?.title,
        v?.sku,
        statusLabel(product.status),
        manufacturerName,
        money(v?.price_cents),
        money(v?.cost_cents),
        v?.stock_quantity,
        v?.available_stock,
        v?.gtin,
        product.ncm,
        v?.external_id ?? product.external_id,
      ]),
    ),
  )
}

async function loadProducts() {
  loading.value = true
  clear()
  try {
    const [mfgs] = await Promise.all([
      apiRequest<ManufacturerModel[]>('/api/v1/admin/manufacturers').catch(() => []),
      (async () => {
        const all: ProductDetail[] = []
        for (let page = 1; ; page++) {
          const res = await apiRequest<Paginated<ProductDetail>>(`/api/v1/admin/products?per_page=100&page=${page}`)
          all.push(...res.items)
          if (!res.items.length || all.length >= res.total) break
        }
        products.value = all
      })(),
    ])
    manufacturers.value = mfgs
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function createProduct() {
  clear()
  try {
    const created = await apiRequest<ProductDetail>('/api/v1/admin/products', {
      method: 'POST',
      body: JSON.stringify({
        ...newProduct,
        affiliate_url: newProduct.product_type === 'affiliate' ? newProduct.affiliate_url.trim() : undefined,
      }),
    })
    // SKUs and photos are added on the edit screen.
    router.push(`/products/${created.id}`)
  } catch (err) {
    showError(err)
  }
}

async function deleteProduct(product: ProductDetail) {
  clear()
  try {
    const result = await deleteOrArchiveProduct(product)
    if (result.outcome === 'deleted') {
      products.value = products.value.filter((p) => p.id !== product.id)
      showSuccess(t('prod.deleted'))
    } else if (result.outcome === 'archived' && result.product) {
      products.value = products.value.map((p) => (p.id === product.id ? result.product! : p))
      showSuccess(t('prod.archived'))
    }
  } catch (err) {
    showError(err)
  }
}

onMounted(loadProducts)
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="label" style="margin-bottom: 8px">{{ t('prod.eyebrow') }}</div>
        <h1 class="display display--md">{{ t('prod.title') }}</h1>
      </div>
      <div class="ob-row" style="align-items: center">
        <span class="label mono">{{ products.length }} {{ t('common.items') }}</span>
        <button type="button" class="btn btn--sm" :disabled="exporting || !rows.length" @click="exportCsv">{{ t('common.exportCsv') }}</button>
      </div>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <form class="card prod-new" @submit.prevent="createProduct">
      <input
        v-model="newProduct.title"
        required
        class="field"
        :placeholder="t('prod.placeholderTitle')"
        :aria-label="t('prod.fieldTitle')"
      />
      <select v-model="newProduct.product_type" class="field" :aria-label="t('files.fieldType')">
        <option value="physical">{{ t('files.typePhysical') }}</option>
        <option value="digital">{{ t('files.typeDigital') }}</option>
        <option value="affiliate">{{ t('files.typeAffiliate') }}</option>
      </select>
      <select v-model="newProduct.status" class="field" :aria-label="t('prod.fieldStatus')">
        <option value="active">{{ statusLabel('active') }}</option>
        <option value="draft">{{ statusLabel('draft') }}</option>
        <option value="archived">{{ statusLabel('archived') }}</option>
      </select>
      <button type="submit" class="btn btn--primary">{{ t('prod.createBtn') }}</button>
      <div v-if="newProduct.product_type === 'affiliate'" class="field-wrap prod-new-link">
        <label class="label" for="new-affiliate-url">{{ t('pe.affiliateUrl') }}</label>
        <input id="new-affiliate-url" v-model.trim="newProduct.affiliate_url" type="url" maxlength="2048" pattern="https?://.+" required class="field" placeholder="https://" />
        <span class="muted">{{ t('pe.affiliateUrlHint') }}</span>
      </div>
    </form>

    <section class="card">
      <div class="prod-tools">
        <div class="tabs" role="tablist">
          <button v-for="s in TABS" :key="s" type="button" role="tab" class="tab" :aria-selected="tab === s" @click="tab = s">
            {{ s === 'all' ? t('common.all') : statusLabel(s) }} ({{ count(s) }})
          </button>
        </div>
        <div class="prod-filters">
          <button type="button" class="btn" :aria-pressed="lowStockOnly" @click="lowStockOnly = !lowStockOnly">
            {{ lowStockOnly ? '✓ ' : '' }}{{ t('prod.lowStockOnly') }}
          </button>
          <select
            v-if="manufacturers.length > 0"
            v-model="manufacturerFilter"
            class="field"
            :aria-label="t('prod.colManufacturer')"
          >
            <option value="">{{ t('prod.allManufacturers') }}</option>
            <option v-for="m in manufacturers" :key="m.id" :value="m.id">{{ m.name }}</option>
          </select>
          <input v-model="search" type="search" class="field" :placeholder="t('prod.search')" :aria-label="t('prod.search')" />
        </div>
      </div>

      <div v-if="loading" class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
      <p v-else-if="!rows.length" class="muted">{{ t('prod.empty') }}</p>
      <div v-else class="prod-scroll">
        <table class="table">
          <thead>
            <tr>
              <th style="width: 64px"><span class="sr-only">{{ t('prod.fieldTitle') }}</span></th>
              <th :aria-sort="ariaSort('title')">
                <button type="button" class="sort-btn" :aria-label="t('ax.sortBy', { col: t('prod.fieldTitle') })" @click="sortBy('title')">
                  {{ t('prod.fieldTitle') }}<span class="sort-ind" aria-hidden="true">{{ sortKey === 'title' ? (sortDir === 'asc' ? '▲' : '▼') : '' }}</span>
                </button>
              </th>
              <th :aria-sort="ariaSort('manufacturer')">
                <button type="button" class="sort-btn" :aria-label="t('ax.sortBy', { col: t('prod.colManufacturer') })" @click="sortBy('manufacturer')">
                  {{ t('prod.colManufacturer') }}<span class="sort-ind" aria-hidden="true">{{ sortKey === 'manufacturer' ? (sortDir === 'asc' ? '▲' : '▼') : '' }}</span>
                </button>
              </th>
              <th class="num" :aria-sort="ariaSort('price')">
                <button type="button" class="sort-btn" :aria-label="t('ax.sortBy', { col: t('prod.colPrice') })" @click="sortBy('price')">
                  {{ t('prod.colPrice') }}<span class="sort-ind" aria-hidden="true">{{ sortKey === 'price' ? (sortDir === 'asc' ? '▲' : '▼') : '' }}</span>
                </button>
              </th>
              <th class="num" :aria-sort="ariaSort('stock')">
                <button type="button" class="sort-btn" :aria-label="t('ax.sortBy', { col: t('prod.colAvailable') })" @click="sortBy('stock')">
                  {{ t('prod.colAvailable') }}<span class="sort-ind" aria-hidden="true">{{ sortKey === 'stock' ? (sortDir === 'asc' ? '▲' : '▼') : '' }}</span>
                </button>
              </th>
              <th :aria-sort="ariaSort('status')">
                <button type="button" class="sort-btn" :aria-label="t('ax.sortBy', { col: t('prod.fieldStatus') })" @click="sortBy('status')">
                  {{ t('prod.fieldStatus') }}<span class="sort-ind" aria-hidden="true">{{ sortKey === 'status' ? (sortDir === 'asc' ? '▲' : '▼') : '' }}</span>
                </button>
              </th>
              <th><span class="sr-only">{{ t('ax.actions') }}</span></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in rows" :key="row.product.id">
              <td>
                <img v-if="row.image" :src="row.image" alt="" class="prod-thumb" loading="lazy" />
                <span v-else class="prod-thumb"></span>
              </td>
              <td>
                <router-link :to="`/products/${row.product.id}`" class="prod-name">{{ row.product.title }}</router-link>
                <div class="muted mono prod-sub">
                  <template v-if="row.product.product_type === 'affiliate'">{{ t('files.typeAffiliate') }}</template>
                  <template v-else>{{ row.product.variants.length }} SKU</template>
                  · {{ row.product.slug }}<template v-if="row.product.external_id"> · {{ row.product.external_id }}</template>
                </div>
              </td>
              <td :class="{ muted: !row.manufacturerName }">{{ row.manufacturerName || '—' }}</td>
              <td class="num">
                <template v-if="row.price !== null"><span v-if="row.hasRange" class="muted">{{ t('prod.from') }} </span>{{ formatCents(row.price) }}</template>
                <span v-else class="muted">—</span>
              </td>
              <td class="num" :class="{ muted: !row.stock }">{{ row.stock ?? '—' }}</td>
              <td>
                <span class="status" :class="{ 'status--on': row.product.status === 'active' }">{{ statusLabel(row.product.status) }}</span>
              </td>
              <td>
                <div class="prod-actions">
                  <router-link :to="`/products/${row.product.id}`" class="btn btn--sm">{{ t('prod.edit') }}</router-link>
                  <button type="button" class="btn btn--ghost btn--sm" @click="deleteProduct(row.product)">{{ t('common.delete') }}</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>

<style scoped>
.prod-new { display: grid; grid-template-columns: minmax(0, 1fr) minmax(140px, 200px) minmax(120px, 160px) auto; gap: 12px; }
.prod-new-link { grid-column: 1 / -1; }
.prod-tools { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 12px; }
.prod-filters { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; }
.prod-filters .field { width: auto; min-width: 180px; max-width: 280px; }
.prod-scroll { overflow-x: auto; }
.prod-thumb { display: block; width: 48px; height: 48px; object-fit: cover; background: var(--color-surface2); border: 1px solid var(--color-hairline); }
.prod-name { color: var(--color-white); text-decoration: none; font-weight: 500; }
.prod-name:hover { color: var(--color-primary); }
.prod-sub { font-size: 12px; margin-top: 2px; }
.prod-actions { display: flex; justify-content: flex-end; gap: 8px; }
.table th.num, .table td.num { padding-right: 28px; white-space: nowrap; }
@media (max-width: 800px) { .prod-new { grid-template-columns: 1fr; } }
</style>
