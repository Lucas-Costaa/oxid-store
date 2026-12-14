<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import {
  cheapestVariant,
  childCollections,
  collections,
  coverImage,
  formatCents,
  listProducts,
  loadManufacturers,
  manufacturers,
  type ProductDetail,
} from '../lib/api'

const route = useRoute()
const open = ref(false)
const root = ref<HTMLElement | null>(null)
const newest = ref<ProductDetail[]>([])
let closing: ReturnType<typeof setTimeout> | undefined
let loaded = false

function show() {
  clearTimeout(closing)
  open.value = true
  if (loaded) return
  loaded = true
  loadManufacturers()
  listProducts({ perPage: 2 })
    .then((res) => (newest.value = res.items))
    .catch(() => (loaded = false))
}

/** Uma pequena folga para o ponteiro atravessar do botão ao painel. */
function hideSoon() {
  clearTimeout(closing)
  closing = setTimeout(() => (open.value = false), 180)
}

function toggle() {
  if (open.value) open.value = false
  else show()
}

function outside(event: Event) {
  if (!root.value?.contains(event.target as Node)) open.value = false
}

function escape(event: KeyboardEvent) {
  if (event.key === 'Escape') open.value = false
}

watch(() => route.fullPath, () => (open.value = false))
onMounted(() => {
  document.addEventListener('pointerdown', outside)
  document.addEventListener('keydown', escape)
})
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', outside)
  document.removeEventListener('keydown', escape)
  clearTimeout(closing)
})
</script>

<template>
  <div ref="root" @mouseenter="show" @mouseleave="hideSoon">
    <button
      type="button"
      class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg cursor-pointer transition-colors"
      :class="open || route.path.startsWith('/c/') ? 'text-stone-900 bg-stone-100' : 'text-stone-600 hover:text-stone-900 hover:bg-stone-100/70'"
      :aria-expanded="open"
      aria-controls="mega-menu"
      @click="toggle"
    >
      Categorias
      <svg class="w-3 h-3 transition-transform" :class="{ 'rotate-180': open }" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>

    <div v-if="open" id="mega-menu" class="absolute inset-x-0 top-full bg-white border-b border-stone-200 font-normal">
      <div class="max-w-6xl mx-auto px-4 sm:px-6 py-8 grid grid-cols-12 gap-8">
        <div class="col-span-6">
          <h2 class="text-sm font-semibold text-stone-900 mb-3">Coleções</h2>
          <p v-if="!collections.length" class="text-sm text-stone-500">As coleções da loja aparecem aqui.</p>
          <ul class="grid grid-cols-2 gap-x-4 gap-y-1">
            <li v-for="col in childCollections(null).slice(0, 12)" :key="col.id">
              <router-link :to="`/c/${col.slug}`" class="flex items-center gap-3 rounded-xl px-3 py-2 -mx-3 hover:bg-stone-100">
                <img v-if="col.image_url" :src="col.image_url" alt="" class="w-10 h-10 rounded-lg object-cover shrink-0" />
                <span class="min-w-0">
                  <span class="block text-sm text-stone-900">{{ col.name }}</span>
                  <span v-if="col.description" class="block text-xs text-stone-500 line-clamp-1">{{ col.description }}</span>
                </span>
              </router-link>
              <ul v-if="childCollections(col.id).length" class="mb-2">
                <li v-for="sub in childCollections(col.id).slice(0, 6)" :key="sub.id">
                  <router-link :to="`/c/${sub.slug}`" class="block py-1 text-xs text-stone-500 hover:text-stone-900">{{ sub.name }}</router-link>
                </li>
              </ul>
            </li>
          </ul>
          <router-link to="/catalog" class="inline-block mt-4 text-sm font-semibold text-red-400 hover:underline">Ver o catálogo completo</router-link>
        </div>

        <div class="col-span-2">
          <template v-if="manufacturers.length">
            <h2 class="text-sm font-semibold text-stone-900 mb-3">Marcas</h2>
            <ul class="space-y-2 text-sm">
              <li v-for="m in manufacturers.slice(0, 8)" :key="m.id">
                <router-link :to="{ path: '/catalog', query: { manufacturer: m.slug } }" class="text-stone-600 hover:text-stone-900">{{ m.name }}</router-link>
              </li>
            </ul>
          </template>
        </div>

        <div class="col-span-4">
          <h2 class="text-sm font-semibold text-stone-900 mb-3">Chegaram agora</h2>
          <ul class="grid grid-cols-2 gap-3">
            <li v-for="item in newest" :key="item.id">
              <router-link :to="`/p/${item.slug}`" class="block group">
                <span class="block aspect-square rounded-xl bg-stone-100 overflow-hidden">
                  <img v-if="coverImage(item)" :src="coverImage(item)" alt="" class="w-full h-full object-cover" />
                </span>
                <span class="block mt-2 text-xs text-stone-900 line-clamp-1 group-hover:text-red-400">{{ item.title }}</span>
                <span v-if="cheapestVariant(item) && !item.subscription_only && !item.price_on_request" class="block text-xs font-mono text-stone-500">{{ formatCents(cheapestVariant(item)!.price_cents) }}</span>
              </router-link>
            </li>
          </ul>
        </div>
      </div>
    </div>
  </div>
</template>
