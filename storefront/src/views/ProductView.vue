<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import FavoriteButton from '../components/FavoriteButton.vue'
import ImageLightbox from '../components/ImageLightbox.vue'
import ProductCard from '../components/ProductCard.vue'
import ProductShelf from '../components/ProductShelf.vue'
import StarRating from '../components/StarRating.vue'
import SubscribeBox from '../components/SubscribeBox.vue'
import ProductReviews from '../components/reviews/ProductReviews.vue'
import {
  addToCart,
  discountPercent,
  formatCents,
  getProduct,
  installmentHint,
  quoteInstallments,
  listProducts,
  onSale,
  resolveMediaUrl,
  swatchColor,
  type ProductDetail,
  priceRequestLink,
  isWebLink,
  isWhatsAppLink,
} from '../lib/api'
import { recent, rememberViewed } from '../lib/saved'
import { applyProductRatingLd, setPageTitle } from '../lib/seo'
import { cartDrawerOpen, notify, openCartDrawer } from '../lib/ui'

const route = useRoute()

const product = ref<ProductDetail | null>(null)
const related = ref<ProductDetail[]>([])
const selectedVariantId = ref<string>('')
const selectedImageUrl = ref<string>('')
const quantity = ref(1)
const loading = ref(true)
const adding = ref(false)
const error = ref('')
const notFound = ref(false)
const lightboxIndex = ref<number | null>(null)
const ctaRef = ref<HTMLElement | null>(null)
const ctaVisible = ref(true)
const hint = ref('')
const liveRating = ref<{ average: number | null; count: number } | null>(null)
let stopLd: (() => void) | null = null
let observer: IntersectionObserver | null = null

const selectedVariant = computed(
  () => product.value?.variants.find((v) => v.id === selectedVariantId.value) ?? null,
)
const affiliate = computed(() => product.value?.product_type === 'affiliate')
const affiliateUrl = computed(() => affiliate.value ? product.value?.affiliate_url : null)

const galleryImages = computed(() => {
  if (!product.value) return []
  const urls = new Set<string>()
  const list: string[] = []
  for (const img of product.value.images) {
    const u = resolveMediaUrl(img.url)
    if (u && !urls.has(u)) {
      urls.add(u)
      list.push(u)
    }
  }
  for (const v of product.value.variants) {
    const u = resolveMediaUrl(v.image_url)
    if (u && !urls.has(u)) {
      urls.add(u)
      list.push(u)
    }
  }
  return list
})

const viewedBefore = computed(() => recent.value.filter((slug) => slug !== product.value?.slug).slice(0, 3))

const salePct = computed(() => discountPercent(selectedVariant.value))

function selectVariant(variantId: string) {
  selectedVariantId.value = variantId
  quantity.value = 1
  const v = product.value?.variants.find((x) => x.id === variantId)
  if (v?.image_url) {
    selectedImageUrl.value = resolveMediaUrl(v.image_url)
  } else if (product.value?.images[0]?.url) {
    selectedImageUrl.value = resolveMediaUrl(product.value.images[0].url)
  }
}

const previewToken = computed(() =>
  typeof route.query.preview === 'string' ? route.query.preview : '',
)

async function loadProduct(slug: string) {
  loading.value = true
  error.value = ''
  product.value = null
  notFound.value = false
  liveRating.value = null
  related.value = []
  quantity.value = 1
  try {
    const p = await getProduct(slug, previewToken.value || undefined)
    if (!previewToken.value) rememberViewed(p.slug)
    product.value = p
    setPageTitle(p.seo_title || p.title)
    const firstInStock = p.variants.find((v) => v.available_stock > 0) ?? p.variants[0]
    selectedVariantId.value = firstInStock?.id ?? ''
    selectedImageUrl.value = resolveMediaUrl(firstInStock?.image_url || p.images[0]?.url || '')

    const colSlug = p.collections?.[0]?.slug
    listProducts({ collection: colSlug, perPage: 4 })
      .then((res) => {
        related.value = res.items.filter((item) => item.id !== p.id).slice(0, 3)
      })
      .catch(() => {})
  } catch (err) {
    notFound.value = true
    error.value = err instanceof Error ? err.message : 'Produto não encontrado'
  } finally {
    loading.value = false
  }
}

watch(
  () => route.params.slug,
  (slug) => {
    if (typeof slug === 'string' && slug) {
      loadProduct(slug)
    }
  },
  { immediate: true },
)

async function handleAddToCart() {
  if (affiliate.value || !selectedVariant.value || !product.value) return
  adding.value = true
  error.value = ''
  try {
    await addToCart(selectedVariant.value.id, quantity.value)
    openCartDrawer()
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Não foi possível adicionar'
    notify(error.value, 'error')
  } finally {
    adding.value = false
  }
}

// Average and count: the product carries them, and the review block refreshes them after a change.
const rating = computed(() => ({
  average: liveRating.value ? liveRating.value.average : (product.value?.avg_rating ?? null),
  count: liveRating.value ? liveRating.value.count : (product.value?.review_count ?? 0),
}))

function onSummary(average: number | null, count: number) {
  liveRating.value = { average, count }
}

// Rating in the page's structured data, only while there is an approved review.
watch(
  () => [product.value?.slug, rating.value.average, rating.value.count],
  () => {
    stopLd?.()
    stopLd = product.value
      ? applyProductRatingLd(product.value, rating.value.average, rating.value.count)
      : null
  },
)

// "ou em até 10x de ..." under the price, only when the store's rules offer more than 1x.
let hintFor = 0
watch(
  () => [selectedVariant.value?.price_cents, product.value?.price_on_request, product.value?.subscription_only],
  async () => {
    const v = selectedVariant.value
    hint.value = ''
    if (!v || product.value?.price_on_request || product.value?.subscription_only || v.available_stock <= 0) return
    const mine = ++hintFor
    try {
      const text = installmentHint(await quoteInstallments(v.price_cents))
      if (mine === hintFor) hint.value = text
    } catch {
      // no installments: the line simply does not show
    }
  },
)

const priceLink = computed(() => (product.value ? priceRequestLink(product.value) : null))
const buyBarVisible = computed(() => !!product.value && !ctaVisible.value && !cartDrawerOpen.value)

onMounted(() => {
  observer = new IntersectionObserver(([entry]) => (ctaVisible.value = entry.isIntersecting), { threshold: 0.1 })
})
watch(ctaRef, (el, old) => {
  if (old) observer?.unobserve(old)
  if (el) observer?.observe(el)
})
onBeforeUnmount(() => {
  observer?.disconnect()
  stopLd?.()
})
</script>
<template>
  <div class="space-y-14 pb-24 lg:pb-0">
    <p
      v-if="previewToken && product"
      class="rounded border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900"
      role="status"
    >
      Pré-visualização: só quem tem este link vê esta página. Ela fica ativa por 1 hora e não vale para compra.
    </p>

    <nav aria-label="Você está em" class="flex flex-wrap items-center gap-2 text-xs font-mono text-stone-400">
      <router-link to="/" class="hover:text-stone-900 transition-colors">Início</router-link>
      <span aria-hidden="true">/</span>
      <router-link
        v-if="product?.collections?.[0]"
        :to="`/c/${product.collections[0].slug}`"
        class="hover:text-stone-900 transition-colors"
      >
        {{ product.collections[0].name }}
      </router-link>
      <router-link v-else to="/catalog" class="hover:text-stone-900 transition-colors">Catálogo</router-link>
      <template v-if="product">
        <span aria-hidden="true">/</span>
        <span class="text-stone-700 truncate max-w-xs" aria-current="page">{{ product.title }}</span>
      </template>
    </nav>

    <!-- Skeleton with the final proportions: nothing jumps when the product arrives -->
    <div v-if="loading" class="grid grid-cols-1 lg:grid-cols-12 gap-8 lg:gap-12" aria-busy="true" aria-label="Carregando produto">
      <div class="lg:col-span-7 space-y-3">
        <div class="aspect-square skeleton" />
        <div class="flex gap-2.5"><div v-for="n in 4" :key="n" class="w-20 h-20 skeleton" /></div>
      </div>
      <div class="lg:col-span-5 panel p-6 sm:p-8 space-y-5">
        <div class="skeleton h-4 w-24" /><div class="skeleton h-9 w-2/3" /><div class="skeleton h-16 w-full" />
        <div class="skeleton h-10 w-40" /><div class="skeleton h-12 w-full" />
      </div>
    </div>

    <div v-else-if="!product" class="panel p-10 sm:p-14 text-center space-y-5">
      <p class="font-display text-6xl text-stone-300">404</p>
      <h1 class="text-2xl text-stone-900">{{ notFound ? 'Produto não encontrado' : 'Erro' }}</h1>
      <p class="text-sm text-stone-500">{{ error || 'O produto saiu do ar ou o endereço mudou.' }}</p>
      <div class="flex flex-wrap justify-center gap-3">
        <router-link to="/catalog" class="btn btn--primary">Ver o catálogo</router-link>
        <button v-if="!notFound" type="button" class="btn" @click="loadProduct(String(route.params.slug))">Tentar de novo</button>
      </div>
    </div>

    <div v-else class="grid grid-cols-1 lg:grid-cols-12 gap-8 lg:gap-12 items-start">
      <!-- Gallery -->
      <div class="lg:col-span-7 space-y-3">
        <div class="relative aspect-square panel overflow-hidden flex items-center justify-center">
          <button
            v-if="selectedImageUrl"
            type="button"
            class="w-full h-full block cursor-zoom-in"
            :aria-label="`Ampliar foto de ${product.title}`"
            @click="lightboxIndex = Math.max(0, galleryImages.indexOf(selectedImageUrl))"
          >
            <img :src="selectedImageUrl" :alt="product.title" class="w-full h-full object-cover" width="900" height="900" />
          </button>
          <span v-else class="label">Sem imagem</span>

          <span
            v-if="salePct > 0"
            class="absolute top-4 left-4 px-3 py-1 rounded bg-red-700 text-on-primary text-xs font-mono font-semibold pointer-events-none"
          >
            -{{ salePct }}%
          </span>
        </div>

        <ul v-if="galleryImages.length > 1" class="flex gap-2.5 overflow-x-auto pb-1" aria-label="Fotos do produto">
          <li v-for="(imgUrl, i) in galleryImages" :key="imgUrl" class="shrink-0">
            <button
              type="button"
              class="w-20 h-20 rounded overflow-hidden border cursor-pointer bg-white transition-colors"
              :class="selectedImageUrl === imgUrl ? 'border-red-400' : 'border-stone-300 hover:border-stone-900 opacity-80 hover:opacity-100'"
              :aria-pressed="selectedImageUrl === imgUrl"
              :aria-label="`Ver foto ${i + 1} de ${galleryImages.length}`"
              @click="selectedImageUrl = imgUrl"
            >
              <img :src="imgUrl" alt="" class="w-full h-full object-cover" loading="lazy" />
            </button>
          </li>
        </ul>
      </div>

      <!-- Purchase card -->
      <div class="lg:col-span-5 lg:sticky lg:top-28 panel p-6 sm:p-8 space-y-6">
        <div class="space-y-2">
          <div class="flex flex-wrap items-center gap-2 text-xs font-mono uppercase tracking-wider text-stone-400">
            <router-link
              v-if="product.manufacturer"
              :to="{ path: '/catalog', query: { manufacturer: product.manufacturer.slug } }"
              class="inline-flex items-center gap-1.5 text-stone-600 hover:text-red-400 transition-colors"
            >
              <img v-if="product.manufacturer.logo_url" :src="resolveMediaUrl(product.manufacturer.logo_url)" :alt="product.manufacturer.name" class="w-4 h-4 object-contain rounded-sm" />
              <span>{{ product.manufacturer.name }}</span>
            </router-link>
            <span v-else-if="product.brand">{{ product.brand }}</span>
            <a
              v-if="product.manufacturer?.website"
              :href="product.manufacturer.website"
              target="_blank"
              rel="noopener noreferrer"
              class="text-stone-400 hover:text-stone-700 transition-colors"
              aria-label="Site do fabricante (abre em outra aba)"
            >
              ↗
            </a>
            <span v-if="(product.manufacturer || product.brand) && product.collections?.[0]" aria-hidden="true">·</span>
            <router-link v-if="product.collections?.[0]" :to="`/c/${product.collections[0].slug}`" class="hover:text-red-400 transition-colors">
              {{ product.collections[0].name }}
            </router-link>
          </div>
          <div class="flex items-start justify-between gap-3">
            <h1 class="text-2xl sm:text-3xl text-stone-900 leading-tight">{{ product.title }}</h1>
            <FavoriteButton :slug="product.slug" :title="product.title" />
          </div>
          <a
            v-if="rating.average != null && rating.count > 0"
            href="#avaliacoes"
            class="inline-block"
            :aria-label="`Ver as ${rating.count} avaliações`"
          >
            <StarRating :value="rating.average" :count="rating.count" :size="16" />
          </a>
          <p v-if="product.description" class="text-stone-600 text-sm leading-relaxed pt-1 whitespace-pre-line">{{ product.description }}</p>
          <ul v-if="product.tags?.length" class="flex flex-wrap gap-2 pt-1" aria-label="Etiquetas">
            <li v-for="t in product.tags" :key="t.slug">
              <router-link :to="{ path: '/catalog', query: { tag: t.slug } }" class="chip">#{{ t.name }}</router-link>
            </li>
          </ul>
        </div>

        <!-- Price and stock: never for a price on request or a subscription-only product -->
        <div v-if="selectedVariant && !affiliate && !product.subscription_only && !product.price_on_request" class="pt-5 border-t border-stone-200 space-y-2">
          <div class="flex flex-wrap items-baseline justify-between gap-3">
            <div class="flex items-baseline gap-2.5">
              <span class="text-3xl font-mono font-bold text-stone-900 tabular-nums">{{ formatCents(selectedVariant.price_cents) }}</span>
              <span v-if="onSale(selectedVariant) && selectedVariant.compare_at_price_cents" class="text-sm font-mono text-stone-400 line-through tabular-nums">
                {{ formatCents(selectedVariant.compare_at_price_cents) }}
              </span>
            </div>
            <span
              class="inline-flex items-center gap-1.5 text-xs font-mono px-2.5 py-1 rounded border"
              :class="selectedVariant.available_stock > 0 ? 'bg-emerald-50 text-emerald-800 border-emerald-200' : 'bg-red-50 text-red-400 border-red-200'"
              role="status"
            >
              <span class="w-1.5 h-1.5 rounded-full" :class="selectedVariant.available_stock > 0 ? 'bg-emerald-400' : 'bg-red-400'" />
              {{ selectedVariant.available_stock > 0 ? `${selectedVariant.available_stock} em estoque` : 'Sem estoque' }}
            </span>
          </div>
          <p v-if="hint" class="text-sm text-stone-600">{{ hint }}</p>
        </div>

        <!-- Options -->
        <fieldset v-if="product.variants.length > 1" class="space-y-2.5">
          <div class="flex items-center justify-between text-xs font-mono">
            <legend class="uppercase tracking-wider text-stone-500">Opção</legend>
            <span v-if="selectedVariant" class="text-stone-400">
              SKU: {{ selectedVariant.sku }}<template v-if="selectedVariant.gtin"> · EAN: {{ selectedVariant.gtin }}</template>
            </span>
          </div>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="v in product.variants"
              :key="v.id"
              type="button"
              class="inline-flex items-center gap-2 px-3.5 min-h-11 rounded border text-sm font-medium transition-colors cursor-pointer"
              :class="[
                selectedVariantId === v.id ? 'border-stone-900 bg-stone-900 text-white' : 'border-stone-300 bg-white text-stone-700 hover:border-stone-900',
                v.available_stock <= 0 ? 'opacity-60 line-through' : '',
              ]"
              :aria-pressed="selectedVariantId === v.id"
              @click="selectVariant(v.id)"
            >
              <span v-if="swatchColor(v)" class="w-3.5 h-3.5 rounded-full border border-stone-300 shrink-0" :style="{ backgroundColor: swatchColor(v)! }" />
              <span>{{ v.title }}</span>
            </button>
          </div>
        </fieldset>
        <p v-else-if="selectedVariant && (selectedVariant.sku || selectedVariant.gtin)" class="text-xs font-mono text-stone-400">
          SKU: {{ selectedVariant.sku }}<template v-if="selectedVariant.gtin"> · EAN: {{ selectedVariant.gtin }}</template>
        </p>

        <!-- Quantity and CTA (price on request: no price, no cart button) -->
        <div ref="ctaRef">
          <div v-if="affiliate" class="pt-1">
            <a
              v-if="affiliateUrl"
              :href="affiliateUrl"
              target="_blank"
              rel="sponsored nofollow noopener"
              class="btn btn--primary btn--block"
            >Comprar</a>
          </div>
          <div v-else-if="product.price_on_request" class="space-y-3 pt-1">
            <p class="font-display text-2xl text-stone-900">Preço sob consulta</p>
            <a
              v-if="priceLink"
              :href="priceLink"
              :target="isWebLink(priceLink) ? '_blank' : undefined"
              :rel="isWebLink(priceLink) ? 'noopener noreferrer' : undefined"
              class="btn btn--primary btn--block"
            >
              {{ isWhatsAppLink(priceLink) ? 'Consultar no WhatsApp' : 'Consultar preço' }}
            </a>
            <p v-else class="text-sm text-stone-600">Fale com a loja para saber o preço deste produto.</p>
          </div>

          <div v-else-if="!product.subscription_only" class="flex items-stretch gap-3 pt-1">
            <div class="inline-flex items-center border border-stone-300 rounded bg-stone-100 overflow-hidden" role="group" aria-label="Quantidade">
              <button
                type="button"
                :disabled="quantity <= 1"
                class="w-11 min-h-11 h-full flex items-center justify-center text-stone-700 hover:bg-stone-200 disabled:opacity-35 cursor-pointer"
                aria-label="Diminuir quantidade"
                @click="quantity = Math.max(1, quantity - 1)"
              >−</button>
              <output class="w-10 text-center text-sm font-mono font-semibold" aria-live="polite">{{ quantity }}</output>
              <button
                type="button"
                :disabled="!selectedVariant || quantity >= selectedVariant.available_stock"
                class="w-11 min-h-11 h-full flex items-center justify-center text-stone-700 hover:bg-stone-200 disabled:opacity-35 cursor-pointer"
                aria-label="Aumentar quantidade"
                @click="quantity = Math.min(selectedVariant?.available_stock || 1, quantity + 1)"
              >+</button>
            </div>

            <button
              type="button"
              :disabled="!!previewToken || adding || !selectedVariant || selectedVariant.available_stock <= 0"
              class="btn btn--primary flex-1"
              @click="handleAddToCart"
            >
              {{ adding ? 'Adicionando...' : selectedVariant && selectedVariant.available_stock <= 0 ? 'Produto esgotado' : 'Adicionar ao carrinho' }}
            </button>
          </div>
        </div>

        <SubscribeBox v-if="!affiliate" :variant-ids="product.variants.map((v) => v.id)" :only="product.subscription_only" />

        <p v-if="error" class="rounded border border-red-200 bg-red-50 text-red-400 px-3.5 py-2.5 text-sm" role="alert">{{ error }}</p>

        <ul v-if="!affiliate && !product.price_on_request && !product.subscription_only" class="pt-4 border-t border-stone-200 grid grid-cols-2 gap-3 text-xs text-stone-500">
          <li class="flex items-center gap-2"><span class="w-1.5 h-1.5 bg-red-700" />Preço final antes de pagar</li>
          <li class="flex items-center gap-2"><span class="w-1.5 h-1.5 bg-stone-400" />Estoque reservado no pedido</li>
        </ul>
      </div>
    </div>

    <ProductReviews v-if="product && !previewToken" :slug="product.slug" :title="product.title" @summary="onSummary" />

    <section v-if="related.length > 0" class="space-y-6 pt-6 border-t border-stone-200">
      <div class="flex items-end justify-between">
        <div>
          <p class="label">Continue explorando</p>
          <h2 class="text-xl sm:text-2xl text-stone-900 mt-1">Você também pode gostar</h2>
        </div>
        <router-link to="/catalog" class="text-xs font-mono uppercase text-stone-500 hover:text-red-400">Ver catálogo →</router-link>
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6">
        <ProductCard v-for="item in related" :key="item.id" :product="item" />
      </div>
    </section>

    <section v-if="product && viewedBefore.length" class="space-y-6 pt-6 border-t border-stone-200">
      <h2 class="text-xl sm:text-2xl text-stone-900">Vistos recentemente</h2>
      <ProductShelf :slugs="viewedBefore" />
    </section>

    <ImageLightbox
      v-if="product"
      :images="galleryImages"
      :index="lightboxIndex"
      :alt="product.title"
      @close="lightboxIndex = null"
      @update:index="lightboxIndex = $event"
    />

    <!-- Mobile buy bar: shows when the main button is out of view -->
    <Transition name="fade">
      <div
        v-if="buyBarVisible && product && selectedVariant && !affiliate && !product.subscription_only"
        class="lg:hidden fixed inset-x-0 bottom-0 z-20 border-t border-stone-300 bg-white p-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] flex items-center gap-3"
      >
        <div class="min-w-0 flex-1">
          <p class="truncate text-xs text-stone-500">{{ product.title }}</p>
          <p class="font-mono font-bold text-stone-900 tabular-nums">
            {{ product.price_on_request ? 'Preço sob consulta' : formatCents(selectedVariant.price_cents) }}
          </p>
        </div>
        <a
          v-if="product.price_on_request && priceLink"
          :href="priceLink"
          :target="isWebLink(priceLink) ? '_blank' : undefined"
          :rel="isWebLink(priceLink) ? 'noopener noreferrer' : undefined"
          class="btn btn--primary"
        >Consultar preço</a>
        <button
          v-else-if="!product.price_on_request"
          type="button"
          class="btn btn--primary"
          :disabled="!!previewToken || adding || selectedVariant.available_stock <= 0"
          @click="handleAddToCart"
        >
          {{ selectedVariant.available_stock <= 0 ? 'Esgotado' : adding ? 'Adicionando...' : 'Adicionar' }}
        </button>
      </div>
    </Transition>
  </div>
</template>
