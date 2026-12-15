<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import {
  cart,
  cartTotalCents,
  ensureCart,
  formatCents,
  removeCartItem,
  resolveMediaUrl,
  updateCartItemQty,
} from '../lib/api'
import { useFocusTrap } from '../lib/focus'
import CouponBox from './CouponBox.vue'
import { cartDrawerOpen, closeCartDrawer, notify, notifyError } from '../lib/ui'

const router = useRouter()
const busyItemId = ref<string | null>(null)
const panel = ref<HTMLElement | null>(null)
useFocusTrap(cartDrawerOpen, panel)

const total = computed(() => cartTotalCents(cart.value))
const hasAffiliateItems = computed(() => cart.value?.items.some((item) => item.is_affiliate) ?? false)

watch(cartDrawerOpen, async (open) => {
  if (open) {
    await ensureCart().catch(() => {})
  }
})

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape' && cartDrawerOpen.value) {
    closeCartDrawer()
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))

async function setQty(itemId: string, qty: number) {
  busyItemId.value = itemId
  try {
    await updateCartItemQty(itemId, qty)
  } catch (err) {
    notifyError(err, 'Não foi possível atualizar a quantidade')
  } finally {
    busyItemId.value = null
  }
}

async function removeItem(itemId: string) {
  busyItemId.value = itemId
  try {
    await removeCartItem(itemId)
    notify('Item removido do carrinho')
  } catch (err) {
    notifyError(err, 'Não foi possível remover o item')
  } finally {
    busyItemId.value = null
  }
}

function goTo(path: string) {
  closeCartDrawer()
  router.push(path)
}
</script>

<template>
  <Teleport to="body">
    <Transition name="fade">
      <div
        v-if="cartDrawerOpen"
        class="fixed inset-0 z-40 bg-stone-950/70"
        @click="closeCartDrawer"
      />
    </Transition>

    <Transition name="drawer">
      <aside
        v-if="cartDrawerOpen"
        ref="panel"
        class="fixed inset-y-0 right-0 z-50 w-full max-w-md bg-white border-l border-stone-300 flex flex-col"
        role="dialog"
        aria-modal="true"
        aria-labelledby="cart-drawer-title"
      >
        <!-- Header -->
        <div class="px-6 py-5 border-b border-stone-200 flex items-center justify-between">
          <div class="flex items-center gap-2.5">
            <h2 id="cart-drawer-title" class="text-base text-stone-900">Seu carrinho</h2>
            <span class="text-xs font-mono bg-stone-100 text-stone-600 px-2 py-0.5 rounded-full">
              {{ cart?.items_count ?? 0 }}
            </span>
          </div>
          <button
            type="button"
            data-autofocus
            class="w-11 h-11 rounded flex items-center justify-center text-stone-500 hover:text-stone-900 hover:bg-stone-100 cursor-pointer transition-colors"
            aria-label="Fechar carrinho"
            @click="closeCartDrawer"
          >
            <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </div>

        <!-- Body -->
        <div class="flex-1 overflow-y-auto px-6 py-5">
          <div
            v-if="!cart || cart.items.length === 0"
            class="h-full flex flex-col items-center justify-center text-center py-12 space-y-4"
          >
            <div class="w-14 h-14 rounded-2xl bg-stone-100 flex items-center justify-center text-stone-400">
              <svg class="w-6 h-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6">
                <path d="M6 2 3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4Z" />
                <path d="M3 6h18" />
                <path d="M16 10a4 4 0 0 1-8 0" />
              </svg>
            </div>
            <div class="space-y-1">
              <p class="font-semibold text-stone-900">Seu carrinho está vazio</p>
              <p class="text-sm text-stone-500 max-w-xs">
                Explore o catálogo e adicione seus produtos favoritos.
              </p>
            </div>
            <button
              type="button"
              class="rounded-xl bg-red-700 hover:brightness-110 text-on-primary px-5 py-2.5 text-sm font-semibold cursor-pointer transition-colors"
              @click="goTo('/catalog')"
            >
              Explorar catálogo
            </button>
          </div>

          <div v-else class="divide-y divide-stone-100">
            <div
              v-for="item in cart.items"
              :key="item.id"
              class="py-4 first:pt-0 flex gap-3.5"
              :class="{ 'opacity-60 pointer-events-none': busyItemId === item.id }"
            >
              <!-- Product thumbnail -->
              <button
                type="button"
                class="w-16 h-16 rounded-xl bg-stone-100 border border-stone-200/80 overflow-hidden shrink-0 flex items-center justify-center cursor-pointer"
                :aria-label="`Ver ${item.product_title}`"
                @click="goTo(`/p/${item.product_slug}`)"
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
              </button>

              <div class="flex-1 min-w-0 space-y-2.5">
                <div class="flex items-start justify-between gap-2">
                  <div class="min-w-0">
                    <button
                      type="button"
                      class="text-left font-semibold text-sm text-stone-900 hover:text-red-400 transition-colors cursor-pointer line-clamp-1"
                      @click="goTo(`/p/${item.product_slug}`)"
                    >
                      {{ item.product_title }}
                    </button>
                    <div class="text-xs text-stone-500 mt-0.5 truncate">
                      {{ item.variant_title }} · <span class="font-mono">{{ item.sku }}</span>
                    </div>
                  </div>
                  <button
                    type="button"
                    class="text-xs text-stone-500 hover:text-red-400 underline cursor-pointer shrink-0 transition-colors py-2"
                    :aria-label="`Remover ${item.product_title}`"
                    @click="removeItem(item.id)"
                  >
                    Remover
                  </button>
                </div>

                <p v-if="item.is_affiliate" class="text-sm text-stone-600">
                  Este produto é vendido no marketplace. Remova-o para continuar.
                </p>
                <div v-else class="flex items-center justify-between gap-3">
                  <div class="inline-flex items-center border border-stone-300 rounded bg-stone-100 overflow-hidden" role="group" :aria-label="`Quantidade de ${item.product_title}`">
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

                  <div class="text-right">
                    <div class="font-mono text-sm font-semibold text-stone-900 tabular-nums">
                      {{ formatCents(item.line_total_cents) }}
                    </div>
                    <div v-if="item.quantity > 1" class="text-[11px] font-mono text-stone-400 tabular-nums">
                      {{ formatCents(item.unit_price_cents) }} / un.
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- Footer -->
        <div
          v-if="cart && cart.items.length > 0"
          class="border-t border-stone-200 bg-stone-50/70 px-6 py-5 space-y-4"
        >
          <CouponBox id-prefix="drawer-coupon" />

          <!-- Totals -->
          <div class="space-y-1.5 text-sm">
            <div class="flex justify-between text-stone-600">
              <span>Subtotal</span>
              <span class="font-mono tabular-nums">{{ formatCents(cart.subtotal_cents) }}</span>
            </div>
            <div
              v-if="cart.discount_cents && cart.discount_cents > 0"
              class="flex justify-between text-emerald-700"
            >
              <span>Desconto</span>
              <span class="font-mono tabular-nums">−{{ formatCents(cart.discount_cents) }}</span>
            </div>
            <div class="flex justify-between items-baseline pt-2 border-t border-stone-200">
              <span class="font-semibold text-stone-900">Total estimado</span>
              <span class="font-mono text-lg font-bold text-stone-900 tabular-nums">
                {{ formatCents(total) }}
              </span>
            </div>
          </div>

          <!-- Actions -->
          <div class="space-y-2">
            <button
              type="button"
              :disabled="hasAffiliateItems"
              class="w-full rounded-xl bg-red-700 hover:brightness-110 disabled:opacity-40 text-on-primary font-semibold py-3 text-sm cursor-pointer transition-colors"
              @click="goTo('/checkout')"
            >
              Finalizar Pedido →
            </button>
            <button
              type="button"
              class="w-full rounded-xl border border-stone-300 bg-white hover:bg-stone-100 text-stone-700 font-medium py-2.5 text-xs cursor-pointer transition-colors"
              @click="goTo('/cart')"
            >
              Ver carrinho completo
            </button>
          </div>
        </div>
      </aside>
    </Transition>
  </Teleport>
</template>
