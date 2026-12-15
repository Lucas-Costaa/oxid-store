<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  cart,
  cartTotalCents,
  ensureCart,
  formatCents,
  removeCartItem,
  resolveMediaUrl,
  updateCartItemQty,
} from '../lib/api'
import CouponBox from '../components/CouponBox.vue'
import { notify } from '../lib/ui'

const error = ref('')
const loading = ref(true)

const total = computed(() => cartTotalCents(cart.value))
const hasAffiliateItems = computed(() => cart.value?.items.some((item) => item.is_affiliate) ?? false)

onMounted(async () => {
  try {
    await ensureCart()
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Erro ao carregar carrinho'
  } finally {
    loading.value = false
  }
})

async function setQty(itemId: string, qty: number) {
  error.value = ''
  try {
    await updateCartItemQty(itemId, qty)
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Erro ao atualizar quantidade'
  }
}

async function remove(itemId: string) {
  error.value = ''
  try {
    await removeCartItem(itemId)
    notify('Item removido do carrinho')
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Erro ao remover item'
  }
}

</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-end justify-between gap-4 pb-5 border-b border-stone-200">
      <div>
        <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Sacola</p>
        <h1 class="text-3xl font-bold tracking-tight text-stone-900 mt-1">Seu Carrinho</h1>
      </div>
      <router-link to="/catalog" class="text-xs font-mono uppercase text-stone-500 hover:text-stone-900">
        ← Continuar comprando
      </router-link>
    </div>

    <div v-if="error" class="rounded-2xl bg-red-50 border border-red-200 text-red-400 px-4 py-3 text-sm">
      {{ error }}
    </div>

    <div v-if="loading" class="text-sm text-stone-500">Carregando carrinho...</div>

    <div
      v-else-if="!cart || cart.items.length === 0"
      class="bg-white rounded-3xl border border-stone-200 p-14 text-center space-y-4"
    >
      <p class="font-semibold text-stone-900">Seu carrinho está vazio.</p>
      <p class="text-sm text-stone-500">Adicione produtos do catálogo para iniciar o pedido.</p>
      <router-link
        to="/catalog"
        class="inline-block rounded-xl bg-red-700 hover:brightness-110 text-on-primary px-6 py-2.5 text-sm font-semibold transition-colors"
      >
        Explorar catálogo
      </router-link>
    </div>

    <div v-else class="grid grid-cols-1 lg:grid-cols-3 gap-8 items-start">
      <div class="lg:col-span-2 bg-white rounded-3xl border border-stone-200 divide-y divide-stone-100">
        <div
          v-for="item in cart.items"
          :key="item.id"
          class="p-5 sm:p-6 flex flex-wrap items-center justify-between gap-4"
        >
          <div class="flex items-center gap-4 min-w-0">
            <router-link
              :to="`/p/${item.product_slug}`"
              class="w-16 h-16 rounded-xl bg-stone-100 border border-stone-200/80 overflow-hidden shrink-0 flex items-center justify-center"
            >
              <img
                v-if="item.image_url"
                :src="resolveMediaUrl(item.image_url)"
                :alt="item.product_title"
                class="w-full h-full object-cover"
              />
              <svg
                v-else
                class="w-5 h-5 text-stone-300"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
              >
                <rect x="3" y="3" width="18" height="18" rx="2" />
                <circle cx="8.5" cy="8.5" r="1.5" />
                <path d="m21 15-5-5L5 21" />
              </svg>
            </router-link>

            <div class="min-w-0">
              <router-link
                :to="`/p/${item.product_slug}`"
                class="font-semibold text-stone-900 hover:text-red-400 transition-colors"
              >
                {{ item.product_title }}
              </router-link>
              <div class="text-xs text-stone-500 mt-0.5">
                {{ item.variant_title }} · <span class="font-mono">{{ item.sku }}</span>
              </div>
              <p v-if="item.is_affiliate" class="mt-1 text-sm text-stone-600">
                Este produto é vendido no marketplace. Remova-o para continuar.
              </p>
              <div v-else class="text-xs font-mono text-stone-400 mt-1 tabular-nums">
                {{ formatCents(item.unit_price_cents) }} / un.
              </div>
            </div>
          </div>

          <div class="flex items-center gap-4">
            <div v-if="!item.is_affiliate" class="inline-flex items-center border border-stone-300 bg-stone-100 rounded overflow-hidden" role="group" :aria-label="`Quantidade de ${item.product_title}`">
              <button
                type="button"
                class="w-10 h-10 flex items-center justify-center text-sm hover:bg-stone-200 cursor-pointer transition-colors"
                :aria-label="item.quantity <= 1 ? 'Remover item' : 'Diminuir quantidade'"
                @click="setQty(item.id, item.quantity - 1)"
              >
                −
              </button>
              <output class="px-3 text-sm font-mono font-medium" aria-live="polite">{{ item.quantity }}</output>
              <button
                type="button"
                :disabled="item.quantity >= item.available_stock"
                class="w-10 h-10 flex items-center justify-center text-sm hover:bg-stone-200 disabled:opacity-35 cursor-pointer transition-colors"
                aria-label="Aumentar quantidade"
                @click="setQty(item.id, item.quantity + 1)"
              >
                +
              </button>
            </div>

            <span v-if="!item.is_affiliate" class="font-mono font-semibold text-stone-900 w-24 text-right tabular-nums">
              {{ formatCents(item.line_total_cents) }}
            </span>

            <button
              type="button"
              class="text-xs text-stone-500 hover:text-red-400 underline cursor-pointer transition-colors py-2"
              :aria-label="`Remover ${item.product_title}`"
              @click="remove(item.id)"
            >
              Remover
            </button>
          </div>
        </div>
      </div>

      <aside class="lg:sticky lg:top-28 bg-white rounded-3xl border border-stone-200 p-6 space-y-5">
        <h2 class="font-semibold text-stone-900">Resumo do pedido</h2>

        <CouponBox id-prefix="cart-coupon" />

        <div class="space-y-2 text-sm pt-2 border-t border-stone-100">
          <div class="flex justify-between text-stone-600">
            <span>Subtotal ({{ cart.items_count }} item(ns))</span>
            <span class="font-mono tabular-nums">{{ formatCents(cart.subtotal_cents) }}</span>
          </div>
          <div
            v-if="cart.discount_cents && cart.discount_cents > 0"
            class="flex justify-between text-emerald-700"
          >
            <span>Desconto</span>
            <span class="font-mono tabular-nums">−{{ formatCents(cart.discount_cents) }}</span>
          </div>
          <div class="flex justify-between items-baseline pt-3 border-t border-stone-100">
            <span class="font-semibold text-stone-900">Total</span>
            <span class="font-mono text-xl font-bold text-stone-900 tabular-nums">
              {{ formatCents(total) }}
            </span>
          </div>
        </div>

        <router-link
          v-if="!hasAffiliateItems"
          to="/checkout"
          class="block text-center rounded-xl bg-red-700 hover:brightness-110 text-on-primary font-semibold py-3 text-sm transition-colors"
        >
          Ir para o Checkout →
        </router-link>
      </aside>
    </div>
  </div>
</template>
