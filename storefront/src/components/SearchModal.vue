<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import {
  cheapestVariant,
  collections,
  coverImage,
  formatCents,
  listProducts,
  type ProductDetail,
} from '../lib/api'
import { closeSearch, openSearch, searchOpen } from '../lib/ui'

const router = useRouter()
const query = ref('')
const results = ref<ProductDetail[]>([])
const loading = ref(false)
const inputEl = ref<HTMLInputElement | null>(null)

let debounceTimer: number | undefined

watch(searchOpen, async (open) => {
  if (open) {
    await nextTick()
    inputEl.value?.focus()
  } else {
    query.value = ''
    results.value = []
  }
})

watch(query, (val) => {
  window.clearTimeout(debounceTimer)
  const trimmed = val.trim()
  if (!trimmed) {
    results.value = []
    loading.value = false
    return
  }
  loading.value = true
  debounceTimer = window.setTimeout(async () => {
    try {
      const res = await listProducts({ search: trimmed, perPage: 6 })
      if (query.value.trim() === trimmed) {
        results.value = res.items
      }
    } catch {
      results.value = []
    } finally {
      loading.value = false
    }
  }, 200)
})

function onKeydown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    if (searchOpen.value) closeSearch()
    else openSearch()
  } else if (e.key === 'Escape' && searchOpen.value) {
    closeSearch()
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  window.clearTimeout(debounceTimer)
})

function submitFullSearch() {
  const q = query.value.trim()
  closeSearch()
  router.push(q ? { path: '/catalog', query: { q } } : { path: '/catalog' })
}

function goTo(path: string) {
  closeSearch()
  router.push(path)
}
</script>

<template>
  <Teleport to="body">
    <Transition name="fade">
      <div
        v-if="searchOpen"
        class="fixed inset-0 z-50 bg-stone-950/50 backdrop-blur-[2px] flex items-start justify-center p-4 sm:pt-20"
        @click.self="closeSearch"
      >
        <div
          class="w-full max-w-xl bg-white rounded-2xl border border-stone-200 shadow-2xl overflow-hidden"
          role="dialog"
          aria-modal="true"
          aria-label="Buscar produtos"
        >
          <!-- Search input -->
          <form class="flex items-center gap-3 px-5 py-4 border-b border-stone-200" @submit.prevent="submitFullSearch">
            <svg class="w-5 h-5 text-stone-400 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="11" cy="11" r="8" />
              <path d="m21 21-4.3-4.3" />
            </svg>
            <input
              ref="inputEl"
              v-model="query"
              type="search"
              placeholder="Buscar produtos, coleções ou SKU..."
              class="flex-1 text-sm text-stone-900 placeholder:text-stone-400 focus:outline-none bg-transparent"
            />
            <button
              type="button"
              class="text-[11px] font-mono text-stone-400 border border-stone-200 rounded px-1.5 py-0.5 hover:text-stone-700 cursor-pointer"
              @click="closeSearch"
            >
              ESC
            </button>
          </form>

          <!-- Results -->
          <div class="max-h-[60vh] overflow-y-auto p-4">
            <div v-if="!query.trim()" class="space-y-4 py-1">
              <div v-if="collections.length > 0" class="space-y-2.5">
                <p class="text-[11px] font-mono uppercase tracking-wider text-stone-400 px-1">
                  Coleções
                </p>
                <div class="flex flex-wrap gap-2">
                  <button
                    v-for="c in collections"
                    :key="c.id"
                    type="button"
                    class="px-3 py-1.5 rounded-full bg-stone-100 hover:bg-stone-900 hover:text-white text-xs font-medium text-stone-700 transition-colors cursor-pointer"
                    @click="goTo(`/c/${c.slug}`)"
                  >
                    {{ c.name }}
                  </button>
                </div>
              </div>
              <p class="text-xs text-stone-400 px-1">
                Digite o nome do produto e pressione Enter para ver todos os resultados.
              </p>
            </div>

            <div v-else-if="loading" class="py-8 text-center text-sm text-stone-500">
              Buscando no catálogo...
            </div>

            <div v-else-if="results.length === 0" class="py-8 text-center space-y-1">
              <p class="text-sm font-medium text-stone-900">Nenhum produto encontrado</p>
              <p class="text-xs text-stone-500">Tente outro termo ou navegue pelas coleções.</p>
            </div>

            <div v-else class="space-y-1">
              <button
                v-for="p in results"
                :key="p.id"
                type="button"
                class="w-full flex items-center gap-3.5 p-2.5 rounded-xl hover:bg-stone-100/80 transition-colors text-left cursor-pointer"
                @click="goTo(`/p/${p.slug}`)"
              >
                <div class="w-12 h-12 rounded-lg bg-stone-100 overflow-hidden shrink-0">
                  <img
                    v-if="coverImage(p)"
                    :src="coverImage(p)"
                    :alt="p.title"
                    class="w-full h-full object-cover"
                  />
                </div>
                <div class="flex-1 min-w-0">
                  <div class="text-sm font-semibold text-stone-900 truncate">{{ p.title }}</div>
                  <div class="text-xs text-stone-500 truncate">
                    {{ p.brand || p.collections?.[0]?.name || 'Produto' }}
                  </div>
                </div>
                <div class="font-mono text-sm font-semibold text-stone-900 shrink-0 tabular-nums">
                  {{ p.product_type === 'affiliate' ? 'Compra no marketplace' : p.price_on_request ? 'Sob consulta' : p.subscription_only ? 'Por assinatura' : cheapestVariant(p) ? formatCents(cheapestVariant(p)!.price_cents) : '' }}
                </div>
              </button>

              <div class="pt-2 mt-2 border-t border-stone-100">
                <button
                  type="button"
                  class="w-full text-center text-xs font-semibold text-red-400 hover:underline py-1.5 cursor-pointer"
                  @click="submitFullSearch"
                >
                  Ver todos os resultados para "{{ query.trim() }}" →
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
