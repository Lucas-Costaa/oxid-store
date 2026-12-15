<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink, useRouter } from 'vue-router'
import {
  addToCart,
  cheapestVariant,
  coverImage,
  discountPercent,
  formatCents,
  isSoldOut,
  onSale,
  secondaryImage,
  swatchColor,
  totalStock,
  type ProductDetail,
} from '../lib/api'
import { notifyError, openCartDrawer } from '../lib/ui'
import FavoriteButton from './FavoriteButton.vue'
import StarRating from './StarRating.vue'

const props = defineProps<{
  product: ProductDetail
}>()

const router = useRouter()
const adding = ref(false)

const primary = computed(() => cheapestVariant(props.product))
const mainImg = computed(() => coverImage(props.product))
const hoverImg = computed(() => secondaryImage(props.product))
const affiliate = computed(() => props.product.product_type === 'affiliate')
const soldOut = computed(() => !affiliate.value && !props.product.price_on_request && isSoldOut(props.product))
const stock = computed(() => totalStock(props.product))
const salePct = computed(() => discountPercent(primary.value))
const hasMultipleOptions = computed(() => props.product.variants.length > 1)

const swatches = computed(() => {
  const seen = new Set<string>()
  const result: { id: string; title: string; color: string }[] = []
  for (const v of props.product.variants) {
    const color = swatchColor(v)
    if (color && !seen.has(color)) {
      seen.add(color)
      result.push({ id: v.id, title: v.title, color })
    }
  }
  return result.slice(0, 5)
})

async function handleQuickAction(e: Event) {
  e.preventDefault()
  e.stopPropagation()

  if (soldOut.value || !primary.value) return

  if (hasMultipleOptions.value) {
    router.push(`/p/${props.product.slug}`)
    return
  }

  adding.value = true
  try {
    await addToCart(primary.value.id, 1)
    openCartDrawer()
  } catch (err) {
    notifyError(err, 'Não foi possível adicionar ao carrinho')
  } finally {
    adding.value = false
  }
}
</script>

<template>
  <component
    :is="affiliate ? 'article' : RouterLink"
    :to="affiliate ? undefined : `/p/${product.slug}`"
    class="group relative bg-white rounded-2xl border border-stone-200/90 overflow-hidden hover:border-stone-400 hover:-translate-y-0.5 hover:shadow-[0_12px_32px_-16px_rgba(28,25,23,0.18)] transition-all duration-300 flex flex-col"
    :class="{ isolate: affiliate }"
  >
    <RouterLink
      v-if="affiliate"
      :to="`/p/${product.slug}`"
      :aria-label="product.title"
      class="absolute inset-0 z-10 rounded-2xl focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-4px]"
    />
    <!-- Image container -->
    <div class="relative aspect-[4/3] bg-stone-100 overflow-hidden">
      <img
        v-if="mainImg"
        :src="mainImg"
        :alt="product.title"
        loading="lazy"
        class="w-full h-full object-cover transition-transform duration-500 ease-out group-hover:scale-[1.04]"
        :class="{ 'opacity-65 grayscale-[30%]': soldOut }"
      />
      <img
        v-if="hoverImg && !soldOut"
        :src="hoverImg"
        :alt="product.title"
        loading="lazy"
        class="absolute inset-0 w-full h-full object-cover opacity-0 group-hover:opacity-100 group-hover:scale-[1.04] transition-all duration-500 ease-out"
      />
      <div
        v-if="!mainImg"
        class="w-full h-full flex flex-col items-center justify-center gap-2 text-stone-400"
      >
        <svg class="w-8 h-8 opacity-40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <rect x="3" y="3" width="18" height="18" rx="2" />
          <circle cx="8.5" cy="8.5" r="1.5" />
          <path d="m21 15-5-5L5 21" />
        </svg>
        <span class="text-[11px] font-mono uppercase tracking-wider">Sem imagem</span>
      </div>

      <!-- Top-left status / promo badges -->
      <div class="absolute top-3 left-3 flex flex-wrap gap-1.5">
        <span
          v-if="soldOut"
          class="px-2.5 py-1 rounded-full bg-stone-900/85 backdrop-blur-sm text-white text-[11px] font-mono font-medium tracking-wide"
        >
          Esgotado
        </span>
        <span
          v-else-if="salePct > 0"
          class="px-2.5 py-1 rounded-full bg-red-700 text-on-primary text-[11px] font-mono font-semibold tracking-wide"
        >
          -{{ salePct }}%
        </span>
      </div>

      <FavoriteButton :slug="product.slug" :title="product.title" class="absolute top-3 right-3" :class="{ 'z-20': affiliate }" />

      <!-- Quick action bar -->
      <div
        v-if="!affiliate && !soldOut && primary && !product.subscription_only && !product.price_on_request"
        class="absolute inset-x-3 bottom-3 opacity-0 translate-y-1.5 group-hover:opacity-100 group-hover:translate-y-0 transition-all duration-200 hidden sm:block"
      >
        <button
          type="button"
          :disabled="adding"
          class="w-full rounded-xl bg-red-700/95 hover:bg-stone-900 backdrop-blur text-on-primary text-xs font-semibold py-2.5 px-3 shadow-sm cursor-pointer transition-colors"
          @click="handleQuickAction"
        >
          <span v-if="adding">Adicionando...</span>
          <span v-else-if="hasMultipleOptions">Escolher opção ({{ product.variants.length }})</span>
          <span v-else>+ Adicionar ao carrinho</span>
        </button>
      </div>
    </div>

    <!-- Content -->
    <div class="p-5 flex-1 flex flex-col justify-between gap-4">
      <div class="space-y-1.5">
        <div class="flex items-center justify-between gap-2 text-[11px] font-mono uppercase tracking-wider text-stone-400">
          <span class="truncate">{{ product.brand || product.collections?.[0]?.name || 'Catálogo' }}</span>
          <span v-if="product.variants.length > 1" class="shrink-0">
            {{ product.variants.length }} opções
          </span>
        </div>

        <h3 class="font-semibold text-stone-900 group-hover:text-red-400 transition-colors leading-snug line-clamp-1">
          {{ product.title }}
        </h3>

        <StarRating
          v-if="product.avg_rating != null && (product.review_count ?? 0) > 0"
          :value="product.avg_rating"
          :count="product.review_count"
          :size="12"
        />

        <p v-if="product.description" class="text-sm text-stone-500 line-clamp-2 leading-relaxed">
          {{ product.description }}
        </p>

        <!-- Swatches if recognized -->
        <div v-if="swatches.length > 0" class="flex items-center gap-1.5 pt-1">
          <span
            v-for="s in swatches"
            :key="s.id"
            :title="s.title"
            class="w-3.5 h-3.5 rounded-full border border-stone-300 shadow-2xs"
            :style="{ backgroundColor: s.color }"
          />
        </div>
      </div>

      <div v-if="affiliate" class="pt-3 border-t border-stone-100">
        <a
          v-if="product.affiliate_url"
          :href="product.affiliate_url"
          target="_blank"
          rel="sponsored nofollow noopener"
          class="btn btn--primary btn--block relative z-20"
        >Comprar</a>
      </div>
      <div v-else class="flex items-baseline justify-between gap-2 pt-3 border-t border-stone-100">
        <div class="flex items-baseline gap-2">
          <span class="font-mono font-semibold text-stone-900 tabular-nums">
            {{ product.price_on_request ? 'Sob consulta' : product.subscription_only ? 'Por assinatura' : primary ? formatCents(primary.price_cents) : 'Sob consulta' }}
          </span>
          <span
            v-if="!product.subscription_only && !product.price_on_request && primary && onSale(primary) && primary.compare_at_price_cents"
            class="text-xs font-mono text-stone-400 line-through tabular-nums"
          >
            {{ formatCents(primary.compare_at_price_cents) }}
          </span>
        </div>

        <span
          v-if="!product.subscription_only && !product.price_on_request"
          class="text-[11px] font-mono"
          :class="stock > 0 ? 'text-emerald-700' : 'text-stone-400'"
        >
          {{ stock > 0 ? `${stock} disp.` : 'Esgotado' }}
        </span>
      </div>
    </div>
  </component>
</template>
