<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import HeroSlider from '../components/HeroSlider.vue'
import ProductCard from '../components/ProductCard.vue'
import ProductShelf from '../components/ProductShelf.vue'
import { recent } from '../lib/saved'
import { loadThemePages, themePages } from '../lib/theme'
import {
  compareProductPrices,
  collections,
  listProducts,
  storeSettings,
  type ProductDetail,
} from '../lib/api'

const products = ref<ProductDetail[]>([])
const totalProducts = ref(0)
const selectedCollection = ref<string>('')
const sortBy = ref<'featured' | 'price-asc' | 'price-desc' | 'title'>('featured')
const loading = ref(true)
const error = ref('')

const sortedProducts = computed(() => {
  const list = [...products.value]
  if (sortBy.value === 'price-asc' || sortBy.value === 'price-desc') {
    list.sort((a, b) => compareProductPrices(a, b, sortBy.value === 'price-desc'))
  } else if (sortBy.value === 'title') {
    list.sort((a, b) => a.title.localeCompare(b.title))
  }
  return list
})

async function loadProducts(collectionSlug = '') {
  selectedCollection.value = collectionSlug
  loading.value = true
  error.value = ''
  try {
    const res = await listProducts({
      collection: collectionSlug || undefined,
      perPage: 12,
    })
    products.value = res.items
    totalProducts.value = res.total
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Erro ao carregar catálogo'
  } finally {
    loading.value = false
  }
}

const story = computed(() => themePages.value.find((page) => page.layout === 'story'))

onMounted(() => {
  loadProducts()
  loadThemePages()
})
</script>

<template>
  <div class="space-y-16">
    <!-- Hero Banner Slider -->
    <HeroSlider :total-products="totalProducts" />

    <!-- Collections Strip -->
    <section v-if="collections.length > 0" class="space-y-5">
      <div class="flex items-end justify-between gap-4">
        <div>
          <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Navegue por categoria</p>
          <h2 class="text-2xl font-bold tracking-tight text-stone-900 mt-1">Coleções</h2>
        </div>
        <router-link
          to="/catalog"
          class="text-xs font-mono uppercase tracking-wider text-stone-500 hover:text-red-400 transition-colors"
        >
          Ver tudo →
        </router-link>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <router-link
          v-for="(col, idx) in collections.slice(0, 4)"
          :key="col.id"
          :to="`/c/${col.slug}`"
          class="group rounded-2xl bg-white border border-stone-200 hover:border-stone-400 p-5 flex flex-col justify-between gap-4 transition-all hover:-translate-y-0.5 hover:shadow-sm"
        >
          <div class="flex items-center justify-between">
            <span class="text-xs font-mono text-stone-400">
              {{ String(idx + 1).padStart(2, '0') }}
            </span>
            <span class="w-7 h-7 rounded-full bg-stone-100 group-hover:bg-red-700 group-hover:text-on-primary text-stone-600 flex items-center justify-center text-xs transition-colors">
              →
            </span>
          </div>
          <div>
            <h3 class="font-semibold text-stone-900 group-hover:text-red-400 transition-colors">
              {{ col.name }}
            </h3>
            <p v-if="col.description" class="text-xs text-stone-500 mt-1 line-clamp-2 leading-relaxed">
              {{ col.description }}
            </p>
          </div>
        </router-link>
      </div>
    </section>

    <!-- Featured Products Section -->
    <section id="destaques" class="space-y-6 scroll-mt-28">
      <div class="flex flex-col md:flex-row md:items-end justify-between gap-4 pb-5 border-b border-stone-200">
        <div>
          <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Catálogo</p>
          <h2 class="text-2xl sm:text-3xl font-bold tracking-tight text-stone-900 mt-1">
            Produtos em destaque
          </h2>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <!-- Collection filter pills -->
          <div v-if="collections.length > 0" class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              class="px-3.5 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer border"
              :class="
                selectedCollection === ''
                  ? 'bg-stone-900 text-white border-stone-900'
                  : 'bg-white text-stone-600 border-stone-200 hover:border-stone-400'
              "
              @click="loadProducts('')"
            >
              Todos
            </button>
            <button
              v-for="col in collections.slice(0, 5)"
              :key="col.id"
              type="button"
              class="px-3.5 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer border"
              :class="
                selectedCollection === col.slug
                  ? 'bg-stone-900 text-white border-stone-900'
                  : 'bg-white text-stone-600 border-stone-200 hover:border-stone-400'
              "
              @click="loadProducts(col.slug)"
            >
              {{ col.name }}
            </button>
          </div>

          <!-- Sort select -->
          <select
            v-model="sortBy"
            aria-label="Ordenar produtos"
            class="rounded-full border border-stone-200 bg-white px-3.5 py-1.5 text-xs font-medium text-stone-700 focus:outline-none focus:ring-2 focus:ring-stone-900 cursor-pointer"
          >
            <option value="featured">Destaques</option>
            <option value="price-asc">Menor preço</option>
            <option value="price-desc">Maior preço</option>
            <option value="title">Nome (A–Z)</option>
          </select>
        </div>
      </div>

      <div v-if="error" class="rounded-2xl bg-red-50 border border-red-200 text-red-400 px-5 py-4 text-sm">
        {{ error }}
      </div>

      <!-- Loading skeletons -->
      <div v-if="loading" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6">
        <div
          v-for="n in 6"
          :key="n"
          class="bg-white rounded-2xl border border-stone-200 overflow-hidden animate-pulse"
        >
          <div class="aspect-[4/3] bg-stone-200/70" />
          <div class="p-5 space-y-3">
            <div class="h-3 w-20 bg-stone-200 rounded" />
            <div class="h-5 w-3/4 bg-stone-200 rounded" />
            <div class="h-4 w-full bg-stone-100 rounded" />
            <div class="pt-3 border-t border-stone-100 flex justify-between">
              <div class="h-4 w-20 bg-stone-200 rounded" />
              <div class="h-4 w-12 bg-stone-100 rounded" />
            </div>
          </div>
        </div>
      </div>

      <div
        v-else-if="sortedProducts.length === 0"
        class="rounded-2xl bg-white border border-stone-200 p-12 text-center space-y-3"
      >
        <p class="font-semibold text-stone-900">Nenhum produto ativo encontrado.</p>
        <p class="text-sm text-stone-500">
          {{
            selectedCollection
              ? 'Esta coleção ainda não possui produtos ativos.'
              : 'Cadastre e ative produtos no Painel Admin para vê-los aqui.'
          }}
        </p>
        <button
          v-if="selectedCollection"
          type="button"
          class="inline-block rounded-xl bg-red-700 text-on-primary px-4 py-2 text-xs font-semibold cursor-pointer"
          @click="loadProducts('')"
        >
          Ver todos os produtos
        </button>
      </div>

      <template v-else>
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6">
          <ProductCard v-for="product in sortedProducts" :key="product.id" :product="product" />
        </div>

        <div v-if="totalProducts > sortedProducts.length" class="flex justify-center pt-2">
          <router-link
            :to="selectedCollection ? `/c/${selectedCollection}` : '/catalog'"
            class="inline-flex items-center gap-2 rounded-xl border border-stone-300 bg-white hover:border-stone-900 px-6 py-3 text-sm font-semibold text-stone-900 transition-colors"
          >
            <span>Ver todos os {{ totalProducts }} produtos</span>
            <span aria-hidden="true">→</span>
          </router-link>
        </div>
      </template>
    </section>

    <section v-if="recent.length" class="space-y-6">
      <h2 class="text-2xl font-bold tracking-tight text-stone-900">Vistos recentemente</h2>
      <ProductShelf :slugs="recent.slice(0, 3)" />
    </section>

    <section v-if="story" class="grid md:grid-cols-12 gap-6 items-end rounded-3xl bg-white border border-stone-200 p-8 sm:p-12">
      <div class="md:col-span-8 space-y-3">
        <h2 class="text-3xl font-bold tracking-tight text-stone-900">{{ story.title }}</h2>
        <p class="text-stone-600 max-w-xl">{{ story.description }}</p>
      </div>
      <div class="md:col-span-4 md:text-right">
        <router-link :to="story.path" class="inline-block rounded-xl bg-red-700 text-on-primary px-6 py-3 text-sm font-semibold">Conhecer a loja</router-link>
      </div>
    </section>

    <!-- Editorial Dual Feature Banners -->
    <section class="grid grid-cols-1 lg:grid-cols-2 gap-6">
      <article class="group relative rounded-3xl overflow-hidden border border-stone-200 bg-stone-900 min-h-[300px] flex items-end">
        <img
          src="/banners/editorial-curation.jpg"
          alt="Curadoria de produtos selecionados"
          loading="lazy"
          class="absolute inset-0 w-full h-full object-cover opacity-85 group-hover:scale-[1.03] transition-transform duration-700"
        />
        <div class="absolute inset-0 bg-gradient-to-t from-stone-950/85 via-stone-950/35 to-transparent" />
        <div class="relative z-10 p-7 sm:p-8 space-y-2.5 text-stone-900 max-w-md">
          <span class="text-[11px] font-mono uppercase tracking-widest text-stone-300">
            Seleção curada
          </span>
          <h3 class="text-2xl font-bold tracking-tight leading-tight">
            Design pensado para durar
          </h3>
          <p class="text-sm text-stone-300 leading-relaxed">
            Materiais escolhidos com atenção aos detalhes, variantes claras e estoque sincronizado.
          </p>
          <router-link
            to="/catalog"
            class="inline-flex items-center gap-1.5 pt-2 text-xs font-mono uppercase tracking-wider text-stone-900 hover:text-red-400 transition-colors"
          >
            Explorar catálogo →
          </router-link>
        </div>
      </article>

      <article class="group relative rounded-3xl overflow-hidden border border-stone-200 bg-stone-900 min-h-[300px] flex items-end">
        <img
          src="/banners/editorial-packaging.jpg"
          alt="Envio protegido e pagamento instantâneo"
          loading="lazy"
          class="absolute inset-0 w-full h-full object-cover opacity-85 group-hover:scale-[1.03] transition-transform duration-700"
        />
        <div class="absolute inset-0 bg-gradient-to-t from-stone-950/85 via-stone-950/35 to-transparent" />
        <div class="relative z-10 p-7 sm:p-8 space-y-2.5 text-stone-900 max-w-md">
          <span class="text-[11px] font-mono uppercase tracking-widest text-stone-300">
            Checkout sem atrito
          </span>
          <h3 class="text-2xl font-bold tracking-tight leading-tight">
            Pagamento via Pix & entrega cuidadosa
          </h3>
          <p class="text-sm text-stone-300 leading-relaxed">
            Reserva garantida no pedido, cupons aplicados no carrinho e acompanhamento em tempo real.
          </p>
          <router-link
            to="/account"
            class="inline-flex items-center gap-1.5 pt-2 text-xs font-mono uppercase tracking-wider text-stone-900 hover:text-red-400 transition-colors"
          >
            Acompanhar pedidos →
          </router-link>
        </div>
      </article>
    </section>

    <!-- Trust / Value Pillars -->
    <section class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
      <div class="rounded-2xl bg-white border border-stone-200 p-5 space-y-2">
        <div class="w-8 h-8 rounded-lg bg-stone-100 text-stone-900 flex items-center justify-center">
          <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
          </svg>
        </div>
        <h3 class="text-sm font-semibold text-stone-900">Checkout seguro</h3>
        <p class="text-xs text-stone-500 leading-relaxed">
          Reserva atômica de estoque e confirmação instantânea de pagamento.
        </p>
      </div>

      <div class="rounded-2xl bg-white border border-stone-200 p-5 space-y-2">
        <div class="w-8 h-8 rounded-lg bg-stone-100 text-stone-900 flex items-center justify-center">
          <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M21 10V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16v-2" />
            <path d="m3.3 7 8.7 5 8.7-5M12 22V12" />
          </svg>
        </div>
        <h3 class="text-sm font-semibold text-stone-900">Estoque em tempo real</h3>
        <p class="text-xs text-stone-500 leading-relaxed">
          Disponibilidade real por variante e SKU antes de finalizar a compra.
        </p>
      </div>

      <div class="rounded-2xl bg-white border border-stone-200 p-5 space-y-2">
        <div class="w-8 h-8 rounded-lg bg-stone-100 text-stone-900 flex items-center justify-center">
          <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M10 17h4V5H2v12h3m15 0h2v-3.34a4 4 0 0 0-1.17-2.83L19 9h-5v8h1" />
            <circle cx="7.5" cy="17.5" r="2.5" />
            <circle cx="17.5" cy="17.5" r="2.5" />
          </svg>
        </div>
        <h3 class="text-sm font-semibold text-stone-900">Envio rápido</h3>
        <p class="text-xs text-stone-500 leading-relaxed">
          Preenchimento automático de endereço por CEP e despacho ágil.
        </p>
      </div>

      <div class="rounded-2xl bg-white border border-stone-200 p-5 space-y-2">
        <div class="w-8 h-8 rounded-lg bg-stone-100 text-stone-900 flex items-center justify-center">
          <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
          </svg>
        </div>
        <h3 class="text-sm font-semibold text-stone-900">Suporte direto</h3>
        <p class="text-xs text-stone-500 leading-relaxed">
          {{ storeSettings?.support_email || 'Acompanhe todos os seus pedidos direto na sua conta.' }}
        </p>
      </div>
    </section>
  </div>
</template>
