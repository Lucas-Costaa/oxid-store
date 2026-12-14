<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import {
  cart,
  cartTotalCents,
  collections,
  collectionPath,
  childCollections,
  customer,
  formatCents,
  loadManufacturers,
  manufacturers,
  storeSettings,
} from '../lib/api'
import { favorites } from '../lib/saved'
import { themePages } from '../lib/theme'
import { mobileMenuOpen, openCartDrawer, openSearch } from '../lib/ui'

const route = useRoute()
const closeButton = ref<HTMLButtonElement | null>(null)
const categoriesOpen = ref(route.path.startsWith('/c/'))
let returnFocusTo: HTMLElement | null = null

const storeName = computed(() => storeSettings.value?.store_name || 'OxidStore')
const firstName = computed(() => customer.value?.name.split(' ')[0] ?? '')
const initial = computed(() => (firstName.value || '?').charAt(0).toUpperCase())
const cartCount = computed(() => cart.value?.items_count ?? 0)
const cartTotal = computed(() => cartTotalCents(cart.value))

function close() {
  mobileMenuOpen.value = false
}

function isActive(path: string) {
  return path === '/' ? route.path === '/' : route.path === path || route.path.startsWith(`${path}/`)
}

function rowClass(active: boolean) {
  return active
    ? 'bg-stone-100 text-stone-900 font-semibold before:bg-red-600'
    : 'text-stone-700 hover:bg-stone-100/80 before:bg-transparent'
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && mobileMenuOpen.value) close()
}

/** A gaveta só existe no mobile: se a janela cresce, ela fecha. */
const desktop = typeof window !== 'undefined' ? window.matchMedia('(min-width: 768px)') : null
function onBreakpoint(event: MediaQueryListEvent) {
  if (event.matches) close()
}

watch(mobileMenuOpen, async (open) => {
  document.body.style.overflow = open ? 'hidden' : ''
  if (open) {
    returnFocusTo = document.activeElement as HTMLElement | null
    loadManufacturers()
    await nextTick()
    closeButton.value?.focus()
  } else {
    returnFocusTo?.focus?.()
    returnFocusTo = null
  }
})

watch(() => route.fullPath, close)

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  desktop?.addEventListener('change', onBreakpoint)
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  desktop?.removeEventListener('change', onBreakpoint)
  document.body.style.overflow = ''
})

function withClose(action: () => void) {
  close()
  action()
}

/** Each category followed by what is under it. */
const treeOrder = computed(() => {
  const walk = (parent: string | null): typeof collections.value =>
    childCollections(parent).flatMap((c) => [c, ...walk(c.id)])
  return walk(null)
})
</script>

<template>
  <Teleport to="body">
    <Transition name="fade">
      <div
        v-if="mobileMenuOpen"
        class="md:hidden fixed inset-0 z-40 bg-stone-950/50 backdrop-blur-[2px]"
        @click="close"
      />
    </Transition>

    <Transition name="drawer-left">
      <aside
        v-if="mobileMenuOpen"
        id="mobile-menu"
        class="md:hidden fixed inset-y-0 left-0 z-50 w-[88%] max-w-sm bg-white shadow-2xl flex flex-col rounded-r-3xl overflow-hidden"
        role="dialog"
        aria-modal="true"
        aria-label="Menu da loja"
      >
        <!-- Topo: marca e fechar -->
        <div class="flex items-center justify-between gap-3 pl-5 pr-3 h-16 shrink-0 border-b border-stone-100">
          <router-link to="/" class="inline-flex items-center gap-2.5 min-w-0">
            <svg class="w-8 h-8 shrink-0 rounded-lg" viewBox="0 0 512 512" aria-hidden="true">
              <rect width="512" height="512" rx="108" fill="#121415" />
              <path d="M 145.35 354.65 A 148 148 0 0 1 354.65 145.35" fill="none" stroke="#F4F1EA" stroke-width="62" />
              <path d="M 370.65 161.35 A 148 148 0 0 1 161.35 370.65" fill="none" stroke="#DC2626" stroke-width="62" />
            </svg>
            <span class="text-lg font-bold tracking-tight text-stone-900 truncate">
              {{ storeName }}<span class="text-red-400">.</span>
            </span>
          </router-link>
          <button
            ref="closeButton"
            type="button"
            class="w-10 h-10 shrink-0 rounded-full flex items-center justify-center text-stone-500 hover:text-stone-900 hover:bg-stone-100 cursor-pointer transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-600"
            aria-label="Fechar menu"
            @click="close"
          >
            <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </div>

        <!-- Conteúdo rolável -->
        <div class="flex-1 overflow-y-auto overscroll-contain px-3 py-4">
          <button
            type="button"
            class="w-full flex items-center gap-3 rounded-2xl bg-stone-100 hover:bg-stone-200/70 px-4 h-12 text-sm text-stone-500 cursor-pointer transition-colors"
            @click="withClose(openSearch)"
          >
            <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <circle cx="11" cy="11" r="8" />
              <path d="m21 21-4.3-4.3" />
            </svg>
            Buscar produtos
          </button>

          <nav aria-label="Navegação principal" class="mt-4 space-y-0.5">
            <router-link
              to="/"
              class="relative flex items-center gap-3 h-12 pl-4 pr-3 rounded-xl text-[15px] transition-colors before:absolute before:left-0 before:top-3 before:bottom-3 before:w-[3px] before:rounded-full"
              :class="rowClass(isActive('/'))"
            >
              <svg class="w-[18px] h-[18px] text-stone-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m3 10.5 9-7.5 9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1Z" />
              </svg>
              Início
            </router-link>

            <router-link
              to="/catalog"
              class="relative flex items-center gap-3 h-12 pl-4 pr-3 rounded-xl text-[15px] transition-colors before:absolute before:left-0 before:top-3 before:bottom-3 before:w-[3px] before:rounded-full"
              :class="rowClass(isActive('/catalog'))"
            >
              <svg class="w-[18px] h-[18px] text-stone-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="3" y="3" width="7" height="7" rx="1.5" />
                <rect x="14" y="3" width="7" height="7" rx="1.5" />
                <rect x="3" y="14" width="7" height="7" rx="1.5" />
                <rect x="14" y="14" width="7" height="7" rx="1.5" />
              </svg>
              Todo o catálogo
            </router-link>

            <!-- Categorias: expande no lugar -->
            <div v-if="collections.length">
              <button
                type="button"
                class="relative w-full flex items-center gap-3 h-12 pl-4 pr-3 rounded-xl text-[15px] text-left cursor-pointer transition-colors before:absolute before:left-0 before:top-3 before:bottom-3 before:w-[3px] before:rounded-full"
                :class="rowClass(route.path.startsWith('/c/'))"
                :aria-expanded="categoriesOpen"
                aria-controls="mobile-categories"
                @click="categoriesOpen = !categoriesOpen"
              >
                <svg class="w-[18px] h-[18px] text-stone-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8Z" />
                  <circle cx="7.5" cy="7.5" r="1" fill="currentColor" />
                </svg>
                <span class="flex-1">Categorias</span>
                <span class="text-xs font-mono text-stone-400">{{ collections.length }}</span>
                <svg
                  class="w-4 h-4 text-stone-400 transition-transform duration-200"
                  :class="{ 'rotate-180': categoriesOpen }"
                  viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true"
                >
                  <path d="m6 9 6 6 6-6" />
                </svg>
              </button>
              <div
                id="mobile-categories"
                class="grid transition-[grid-template-rows] duration-250 ease-out"
                :class="categoriesOpen ? 'grid-rows-[1fr]' : 'grid-rows-[0fr]'"
              >
                <ul class="overflow-hidden ml-[29px] border-l border-stone-200" :inert="!categoriesOpen">
                  <li v-for="col in treeOrder" :key="col.id" :style="{ paddingLeft: `${collectionPath(col).length * 14}px` }">
                    <router-link
                      :to="`/c/${col.slug}`"
                      class="block py-2.5 pl-5 pr-3 text-sm rounded-r-xl transition-colors"
                      :class="isActive(`/c/${col.slug}`) ? 'text-red-400 font-semibold' : 'text-stone-600 hover:text-stone-900 hover:bg-stone-100/70'"
                    >
                      {{ col.name }}
                    </router-link>
                  </li>
                </ul>
              </div>
            </div>

            <router-link
              to="/favoritos"
              class="relative flex items-center gap-3 h-12 pl-4 pr-3 rounded-xl text-[15px] transition-colors before:absolute before:left-0 before:top-3 before:bottom-3 before:w-[3px] before:rounded-full"
              :class="rowClass(isActive('/favoritos'))"
            >
              <svg class="w-[18px] h-[18px] text-stone-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M19 14c1.5-1.5 3-3.2 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.8 0-3 .5-4.5 2-1.5-1.5-2.7-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4 3 5.5l7 7Z" />
              </svg>
              <span class="flex-1">Favoritos</span>
              <span v-if="favorites.length" class="min-w-6 h-6 px-1.5 rounded-full bg-red-600 text-on-primary text-xs font-mono flex items-center justify-center">
                {{ favorites.length }}
              </span>
            </router-link>
          </nav>

          <!-- Marcas -->
          <section v-if="manufacturers.length" class="mt-6 px-1" aria-label="Marcas">
            <h2 class="px-3 mb-2.5 text-xs font-semibold text-stone-500">Marcas</h2>
            <ul class="flex flex-wrap gap-2 px-3">
              <li v-for="m in manufacturers.slice(0, 10)" :key="m.id">
                <router-link
                  :to="{ path: '/catalog', query: { manufacturer: m.slug } }"
                  class="inline-flex items-center h-9 px-3.5 rounded-full border border-stone-200 text-sm text-stone-700 hover:border-stone-400 hover:bg-stone-50 transition-colors"
                >
                  {{ m.name }}
                </router-link>
              </li>
            </ul>
          </section>

          <!-- Páginas da loja -->
          <section v-if="themePages.length" class="mt-6 px-1" aria-label="A loja">
            <h2 class="px-3 mb-1 text-xs font-semibold text-stone-500">A loja</h2>
            <ul>
              <li v-for="page in themePages" :key="page.path">
                <router-link
                  :to="page.path"
                  class="block px-3 py-2.5 rounded-xl text-sm transition-colors"
                  :class="isActive(page.path) ? 'text-stone-900 font-semibold bg-stone-100' : 'text-stone-600 hover:text-stone-900 hover:bg-stone-100/70'"
                >
                  {{ page.title }}
                </router-link>
              </li>
            </ul>
          </section>
        </div>

        <!-- Rodapé fixo: conta e carrinho -->
        <div class="shrink-0 border-t border-stone-100 bg-white px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))] space-y-3">
          <router-link
            to="/account"
            class="flex items-center gap-3 rounded-2xl bg-stone-100 hover:bg-stone-200/70 p-3 transition-colors"
          >
            <span
              class="w-10 h-10 shrink-0 rounded-full flex items-center justify-center text-sm font-bold"
              :class="customer ? 'bg-stone-900 text-white' : 'bg-white text-stone-500 border border-stone-200'"
            >
              <template v-if="customer">{{ initial }}</template>
              <svg v-else class="w-[18px] h-[18px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                <path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2" />
                <circle cx="12" cy="7" r="4" />
              </svg>
            </span>
            <span class="min-w-0 flex-1">
              <span class="block text-sm font-semibold text-stone-900 truncate">
                {{ customer ? `Olá, ${firstName}` : 'Entrar ou criar conta' }}
              </span>
              <span class="block text-xs text-stone-500 truncate">
                {{ customer ? 'Minha conta e pedidos' : 'Acompanhe seus pedidos' }}
              </span>
            </span>
            <svg class="w-4 h-4 text-stone-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <path d="m9 6 6 6-6 6" />
            </svg>
          </router-link>

          <button
            type="button"
            class="w-full h-12 rounded-2xl bg-stone-900 hover:bg-stone-800 text-white flex items-center justify-between px-5 text-sm font-semibold cursor-pointer transition-colors"
            @click="withClose(openCartDrawer)"
          >
            <span class="inline-flex items-center gap-2.5">
              <svg class="w-[18px] h-[18px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M6 2 3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4Z" />
                <path d="M3 6h18" />
                <path d="M16 10a4 4 0 0 1-8 0" />
              </svg>
              Carrinho
              <span
                class="font-mono text-[11px] leading-none px-1.5 py-1 rounded-full"
                :class="cartCount > 0 ? 'bg-red-600' : 'bg-white/20'"
              >
                {{ cartCount }}
              </span>
            </span>
            <span v-if="cartCount > 0" class="font-mono text-sm">{{ formatCents(cartTotal) }}</span>
          </button>
        </div>
      </aside>
    </Transition>
  </Teleport>
</template>
