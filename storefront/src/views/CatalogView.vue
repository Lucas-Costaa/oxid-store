<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter, type LocationQueryRaw } from 'vue-router'
import ProductCard from '../components/ProductCard.vue'
import {
  cheapestVariant,
  collections,
  childCollections,
  collectionPath,
  isSoldOut,
  listProducts,
  manufacturers,
  type ProductDetail,
} from '../lib/api'
import { setPageTitle } from '../lib/seo'

// Every filter lives in the address: ?q=&manufacturer=&tag=&sort=&stock=1&page=. The collection is
// the path (/c/slug). The API has no sort or stock filter, so with one of them on the page loads
// up to 300 products and sorts here; without them the server pages the list.
const route = useRoute()
const router = useRouter()

const PER_PAGE = 12
const SORTS = [
  { id: 'featured', label: 'Destaques' },
  { id: 'price-asc', label: 'Menor preço' },
  { id: 'price-desc', label: 'Maior preço' },
  { id: 'title', label: 'Nome (A-Z)' },
] as const
type SortId = (typeof SORTS)[number]['id']

const str = (v: unknown) => (typeof v === 'string' ? v : '')
const activeSlug = computed(() => str(route.params.slug))
const q = computed(() => str(route.query.q).trim())
const manufacturerSlug = computed(() => str(route.query.manufacturer))
const tag = computed(() => str(route.query.tag))
const inStockOnly = computed(() => route.query.stock === '1')
const sortBy = computed<SortId>(() => SORTS.find((s) => s.id === route.query.sort)?.id ?? 'featured')
const page = computed(() => Math.max(1, parseInt(str(route.query.page), 10) || 1))

const activeCollection = computed(() => collections.value.find((c) => c.slug === activeSlug.value) ?? null)
const trail = computed(() => (activeCollection.value ? collectionPath(activeCollection.value) : []))
// Inside a category the chips offer what is under it; a last level offers its neighbours.
const chips = computed(() => {
  const current = activeCollection.value
  if (!current) return childCollections(null)
  const under = childCollections(current.id)
  return under.length ? under : childCollections(current.parent_id ?? null)
})
const activeManufacturer = computed(() => manufacturers.value.find((m) => m.slug === manufacturerSlug.value) ?? null)

const searchInput = ref(q.value)
const loading = ref(true)
const error = ref('')
const all = ref<ProductDetail[]>([])
const serverTotal = ref(0)
const clientMode = computed(() => sortBy.value !== 'featured' || inStockOnly.value)

const visible = computed(() => {
  if (!clientMode.value) return all.value
  const list = inStockOnly.value ? all.value.filter((p) => p.price_on_request || !isSoldOut(p)) : [...all.value]
  const price = (p: ProductDetail) => cheapestVariant(p)?.price_cents ?? 0
  if (sortBy.value === 'price-asc') list.sort((a, b) => price(a) - price(b))
  else if (sortBy.value === 'price-desc') list.sort((a, b) => price(b) - price(a))
  else if (sortBy.value === 'title') list.sort((a, b) => a.title.localeCompare(b.title))
  return list
})
const total = computed(() => (clientMode.value ? visible.value.length : serverTotal.value))
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / PER_PAGE)))
const shown = computed(() => (clientMode.value ? visible.value.slice((page.value - 1) * PER_PAGE, page.value * PER_PAGE) : visible.value))

const base = () => ({
  search: q.value || undefined,
  collection: activeSlug.value || undefined,
  manufacturer: manufacturerSlug.value || undefined,
  tag: tag.value || undefined,
})

let run = 0
async function fetchCatalog() {
  const mine = ++run
  loading.value = true
  error.value = ''
  searchInput.value = q.value
  try {
    if (clientMode.value) {
      const out: ProductDetail[] = []
      for (let p = 1; p <= 3; p++) {
        const res = await listProducts({ ...base(), page: p, perPage: 100 })
        out.push(...res.items)
        if (out.length >= res.total) break
      }
      if (mine !== run) return
      all.value = out
    } else {
      const res = await listProducts({ ...base(), page: page.value, perPage: PER_PAGE })
      if (mine !== run) return
      all.value = res.items
      serverTotal.value = res.total
    }
  } catch (err) {
    if (mine === run) error.value = err instanceof Error ? err.message : 'Erro ao carregar o catálogo'
  } finally {
    if (mine === run) loading.value = false
  }
}

// One fetch per change of the data the server sees; sort and page in client mode do not refetch.
watch(
  () => [route.params.slug, q.value, manufacturerSlug.value, tag.value, clientMode.value, clientMode.value ? 0 : page.value],
  fetchCatalog,
  { immediate: true },
)
watch(
  () => [activeCollection.value?.name, q.value],
  () => setPageTitle(activeCollection.value?.name ?? (q.value ? `Busca: ${q.value}` : 'Catálogo')),
  { immediate: true },
)

/** Changes some filters and keeps the rest. A change of filter goes back to page 1. */
function setQuery(patch: Record<string, string | undefined>, keepPage = false) {
  const next: LocationQueryRaw = { ...route.query }
  for (const [k, v] of Object.entries(patch)) {
    if (v) next[k] = v
    else delete next[k]
  }
  if (!keepPage) delete next.page
  if (next.page === '1') delete next.page
  router.push({ path: route.path, query: next })
}

function applySearch() {
  setQuery({ q: searchInput.value.trim() || undefined })
}
function goPage(n: number) {
  setQuery({ page: String(n) }, true)
  window.scrollTo({ top: 0, behavior: 'smooth' })
}
function clearFilters() {
  searchInput.value = ''
  router.push({ path: '/catalog' })
}

const activeFilters = computed(() => {
  const list: { key: string; label: string; clear: () => void }[] = []
  if (q.value) list.push({ key: 'q', label: `Busca: ${q.value}`, clear: () => setQuery({ q: undefined }) })
  if (activeManufacturer.value) list.push({ key: 'm', label: activeManufacturer.value.name, clear: () => setQuery({ manufacturer: undefined }) })
  if (tag.value) list.push({ key: 't', label: `#${tag.value}`, clear: () => setQuery({ tag: undefined }) })
  if (inStockOnly.value) list.push({ key: 's', label: 'Só com estoque', clear: () => setQuery({ stock: undefined }) })
  return list
})
</script>

<template>
  <div class="space-y-8">
    <nav aria-label="Você está em" class="flex items-center gap-2 text-xs font-mono text-stone-400">
      <router-link to="/" class="hover:text-stone-900 transition-colors">Início</router-link>
      <span aria-hidden="true">/</span>
      <router-link v-if="activeCollection" to="/catalog" class="hover:text-stone-900 transition-colors">Catálogo</router-link>
      <span v-if="activeCollection" aria-hidden="true">/</span>
      <template v-for="node in trail" :key="node.id">
        <router-link :to="`/c/${node.slug}`" class="hover:text-stone-900 transition-colors">{{ node.name }}</router-link>
        <span aria-hidden="true">/</span>
      </template>
      <span class="text-stone-700" aria-current="page">{{ activeCollection ? activeCollection.name : 'Catálogo' }}</span>
    </nav>

    <section class="flex flex-col lg:flex-row lg:items-end justify-between gap-6 pb-6 border-b border-stone-200">
      <img
        v-if="activeCollection?.image_url"
        :src="activeCollection.image_url"
        alt=""
        class="w-24 h-24 rounded-2xl object-cover shrink-0"
      />
      <div class="space-y-2 lg:mr-auto">
        <p class="label">Catálogo 01</p>
        <div class="flex flex-wrap items-center gap-3">
          <h1 class="text-3xl sm:text-4xl text-stone-900">{{ activeCollection ? activeCollection.name : 'Catálogo completo' }}</h1>
          <span class="chip cursor-default" aria-live="polite">{{ loading ? '...' : total }} {{ total === 1 ? 'item' : 'itens' }}</span>
        </div>
        <p v-if="activeCollection?.description" class="text-sm text-stone-500 max-w-xl">{{ activeCollection.description }}</p>
      </div>

      <form class="flex gap-2 w-full lg:w-96" role="search" @submit.prevent="applySearch">
        <label class="sr-only" for="catalog-search">Buscar por nome ou SKU</label>
        <input id="catalog-search" v-model="searchInput" type="search" placeholder="Buscar por nome ou SKU" class="field flex-1" />
        <button type="submit" class="btn btn--primary">Buscar</button>
      </form>
    </section>

    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Coleções">
        <router-link to="/catalog" class="chip" :aria-current="!activeSlug ? 'page' : undefined">Todos</router-link>
        <router-link
          v-for="col in chips"
          :key="col.id"
          :to="{ path: `/c/${col.slug}`, query: route.query.q ? { q: route.query.q } : {} }"
          class="chip"
          :aria-current="activeSlug === col.slug ? 'page' : undefined"
        >
          {{ col.name }}
        </router-link>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <label v-if="manufacturers.length > 0" class="sr-only" for="f-manufacturer">Fabricante</label>
        <select
          v-if="manufacturers.length > 0"
          id="f-manufacturer"
          :value="manufacturerSlug"
          class="field field--sm cursor-pointer !w-auto !min-h-9 !py-1"
          @change="setQuery({ manufacturer: ($event.target as HTMLSelectElement).value || undefined })"
        >
          <option value="">Todos os fabricantes</option>
          <option v-for="m in manufacturers" :key="m.id" :value="m.slug">{{ m.name }}</option>
        </select>

        <button type="button" class="chip" :aria-pressed="inStockOnly" @click="setQuery({ stock: inStockOnly ? undefined : '1' })">
          Só com estoque
        </button>

        <label class="sr-only" for="f-sort">Ordenar</label>
        <select
          id="f-sort"
          :value="sortBy"
          class="field !w-auto !min-h-9 !py-1 cursor-pointer"
          @change="setQuery({ sort: ($event.target as HTMLSelectElement).value === 'featured' ? undefined : ($event.target as HTMLSelectElement).value })"
        >
          <option v-for="s in SORTS" :key="s.id" :value="s.id">{{ s.label }}</option>
        </select>
      </div>
    </div>

    <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-2" aria-label="Filtros ativos">
      <button v-for="f in activeFilters" :key="f.key" type="button" class="chip" :aria-label="`Remover filtro ${f.label}`" @click="f.clear">
        {{ f.label }} <span aria-hidden="true">×</span>
      </button>
      <button type="button" class="text-xs underline text-stone-500 hover:text-stone-900 cursor-pointer" @click="clearFilters">Limpar tudo</button>
    </div>

    <div v-if="error" class="panel p-6 space-y-3" role="alert">
      <p class="text-red-400 text-sm">{{ error }}</p>
      <button type="button" class="btn btn--sm" @click="fetchCatalog">Tentar de novo</button>
    </div>

    <div v-else-if="loading" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6" aria-busy="true" aria-label="Carregando produtos">
      <div v-for="n in 6" :key="n" class="panel overflow-hidden">
        <div class="aspect-[4/3] skeleton !rounded-none" />
        <div class="p-5 space-y-3">
          <div class="skeleton h-3 w-20" /><div class="skeleton h-5 w-3/4" /><div class="skeleton h-4 w-full" />
        </div>
      </div>
    </div>

    <div v-else-if="shown.length === 0" class="panel p-10 sm:p-14 text-center space-y-4">
      <p class="font-display text-3xl text-stone-900">NADA AQUI.</p>
      <p class="text-sm text-stone-500">Nenhum produto com estes filtros. Tire um filtro ou veja o catálogo inteiro.</p>
      <button type="button" class="btn btn--primary" @click="clearFilters">Limpar filtros</button>
    </div>

    <template v-else>
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6">
        <ProductCard v-for="product in shown" :key="product.id" :product="product" />
      </div>

      <nav v-if="totalPages > 1" class="flex items-center justify-center gap-3 pt-4" aria-label="Páginas do catálogo">
        <button type="button" :disabled="page <= 1" class="btn btn--sm" @click="goPage(page - 1)">← Anterior</button>
        <span class="label" aria-live="polite">Página {{ page }} de {{ totalPages }}</span>
        <button type="button" :disabled="page >= totalPages" class="btn btn--sm" @click="goPage(page + 1)">Próxima →</button>
      </nav>
    </template>
  </div>
</template>
