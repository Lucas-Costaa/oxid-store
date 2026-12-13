<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { ApiError, customer, formatDate } from '../../lib/api'
import {
  deleteReview,
  formatRating,
  getEligibility,
  listReviews,
  reviewsOn,
  type Eligibility,
  type OwnReview,
  type ReviewPage,
} from '../../lib/reviews'
import { askConfirm, notify, notifyError } from '../../lib/ui'
import ImageLightbox from '../ImageLightbox.vue'
import StarRating from '../StarRating.vue'
import ReviewForm from './ReviewForm.vue'

// The review block of the product page. Four states: reviews off in the store (nothing at all),
// the list answers 404 (nothing), no reviews yet (an invitation), and the list with the form.
const props = defineProps<{ slug: string; title: string }>()
const emit = defineEmits<{ summary: [average: number | null, count: number] }>()

const data = ref<ReviewPage | null>(null)
const page = ref(1)
const loading = ref(true)
const off = ref(false)
const failed = ref(false)
const eligibility = ref<Eligibility | null>(null)
const editing = ref(false)
const lightbox = ref<{ images: string[]; index: number | null; alt: string }>({ images: [], index: null, alt: '' })

const PER_PAGE = 6
const pages = computed(() => Math.max(1, Math.ceil((data.value?.total ?? 0) / PER_PAGE)))
const rows = computed(() =>
  [5, 4, 3, 2, 1].map((n) => {
    const count = data.value?.summary.histogram?.[String(n)] ?? 0
    const total = data.value?.summary.count || 1
    return { n, count, percent: Math.round((count / total) * 100) }
  }),
)

async function load() {
  if (!reviewsOn.value) return
  loading.value = true
  failed.value = false
  try {
    data.value = await listReviews(props.slug, page.value, PER_PAGE)
    emit('summary', data.value.summary.average, data.value.summary.count)
  } catch (err) {
    if (err instanceof ApiError && err.status === 404) off.value = true
    else failed.value = true
  } finally {
    loading.value = false
  }
}

async function loadEligibility() {
  eligibility.value = null
  if (!reviewsOn.value || off.value || !customer.value) return
  try {
    eligibility.value = await getEligibility(props.slug)
  } catch {
    eligibility.value = null
  }
}

watch(() => [props.slug, reviewsOn.value], () => { page.value = 1; off.value = false; load() }, { immediate: true })
watch(page, load)
watch(() => [props.slug, customer.value?.id, reviewsOn.value, off.value], loadEligibility, { immediate: true })

async function saved(review: OwnReview) {
  editing.value = false
  notify('Avaliação enviada. Ela aparece depois que a loja aprovar.', 'success')
  eligibility.value = { enabled: true, eligible: false, reason: 'already_reviewed', review }
  await load()
}

async function remove(review: OwnReview) {
  const ok = await askConfirm({
    title: 'Excluir sua avaliação?',
    message: 'Ela some da página do produto.',
    confirmLabel: 'Excluir',
    danger: true,
  })
  if (!ok) return
  try {
    await deleteReview(review.id)
    notify('Avaliação excluída', 'success')
    await Promise.all([load(), loadEligibility()])
  } catch (err) {
    notifyError(err, 'Não foi possível excluir')
  }
}

function open(images: string[], index: number, author: string) {
  lightbox.value = { images, index, alt: `Foto da avaliação de ${author}` }
}

const STATUS: Record<string, string> = {
  pending: 'Aguardando aprovação da loja',
  approved: 'Publicada',
  rejected: 'Não publicada pela loja',
}
const signInTarget = computed(() => ({ path: '/account', query: { next: `/p/${props.slug}#avaliacoes` } }))
</script>

<template>
  <section v-if="reviewsOn && !off" id="avaliacoes" class="space-y-8 scroll-mt-28" aria-labelledby="reviews-title">
    <header class="flex flex-wrap items-end justify-between gap-4 pb-4 border-b border-stone-200">
      <div>
        <p class="label">Avaliações 01</p>
        <h2 id="reviews-title" class="text-2xl sm:text-3xl text-stone-900 mt-1">O que dizem quem comprou</h2>
      </div>
      <div v-if="data && data.summary.count > 0" class="text-right">
        <p class="font-display text-4xl text-stone-900 tabular-nums">{{ formatRating(data.summary.average ?? 0) }}</p>
        <StarRating :value="data.summary.average" :count="data.summary.count" :size="16" />
      </div>
    </header>

    <div v-if="loading && !data" class="space-y-3" aria-busy="true">
      <div class="skeleton h-6 w-40" /><div class="skeleton h-20 w-full" /><div class="skeleton h-20 w-full" />
    </div>

    <p v-else-if="failed && !data" class="text-sm text-stone-600">
      Não foi possível carregar as avaliações agora.
      <button type="button" class="underline cursor-pointer text-stone-900" @click="load">Tentar de novo</button>
    </p>

    <div v-else-if="data" class="grid grid-cols-1 lg:grid-cols-12 gap-8">
      <div class="lg:col-span-4 space-y-6">
        <dl v-if="data.summary.count > 0" class="space-y-2" aria-label="Distribuição das notas">
          <div v-for="r in rows" :key="r.n" class="flex items-center gap-3 text-xs font-mono">
            <dt class="w-10 text-stone-600">{{ r.n }} ★</dt>
            <dd class="flex-1 h-2 bg-stone-100 rounded overflow-hidden">
              <div class="h-full bg-stone-900" :style="{ width: `${r.percent}%` }" />
            </dd>
            <dd class="w-8 text-right text-stone-500 tabular-nums">{{ r.count }}</dd>
          </div>
        </dl>
        <p v-else class="text-sm text-stone-600">Este produto ainda não tem avaliações.</p>

        <!-- Write area -->
        <div class="panel p-5 space-y-3">
          <p class="label">Sua avaliação</p>
          <template v-if="!customer">
            <p class="text-sm text-stone-600">Quem recebeu este produto pode avaliar. Entre na sua conta para continuar.</p>
            <RouterLink :to="signInTarget" class="btn btn--sm">Entrar</RouterLink>
          </template>
          <template v-else-if="!eligibility">
            <div class="skeleton h-5 w-2/3" />
          </template>
          <template v-else-if="eligibility.reason === 'already_reviewed' && eligibility.review">
            <template v-if="!editing">
              <div class="flex flex-wrap items-center gap-2">
                <StarRating :value="eligibility.review.rating" :show-value="false" />
                <span
                  class="chip cursor-default"
                  :class="eligibility.review.status === 'pending' ? 'border-amber-300 text-amber-800' : ''"
                >{{ STATUS[eligibility.review.status] ?? eligibility.review.status }}</span>
              </div>
              <p v-if="eligibility.review.title" class="font-semibold text-stone-900">{{ eligibility.review.title }}</p>
              <p class="text-sm text-stone-700 whitespace-pre-line break-words">{{ eligibility.review.body }}</p>
              <ul v-if="eligibility.review.images.length" class="flex gap-2">
                <li v-for="img in eligibility.review.images" :key="img.id">
                  <img :src="img.url" :alt="`Sua foto, avaliação de ${title}`" loading="lazy" class="w-16 h-16 object-cover rounded border border-stone-200" />
                </li>
              </ul>
              <p v-if="eligibility.review.status === 'pending'" class="field-help" role="status">
                A loja ainda vai ler a sua avaliação. Depois de aprovada, ela aparece aqui para todo mundo.
              </p>
              <p v-if="eligibility.review.owner_reply" class="text-sm text-stone-700 border-l-2 border-stone-300 pl-3">
                <span class="label block">Resposta da loja</span>{{ eligibility.review.owner_reply }}
              </p>
              <div class="flex gap-2 pt-1">
                <button type="button" class="btn btn--sm" @click="editing = true">Editar</button>
                <button type="button" class="btn btn--sm" @click="remove(eligibility.review)">Excluir</button>
              </div>
            </template>
            <ReviewForm v-else :slug="slug" :review="eligibility.review" @saved="saved" @cancel="editing = false" />
          </template>
          <template v-else-if="eligibility.eligible">
            <ReviewForm :slug="slug" @saved="saved" />
          </template>
          <p v-else-if="eligibility.reason === 'not_purchased'" class="text-sm text-stone-600">
            Só quem recebeu este produto pode avaliar. Depois da entrega, volte aqui.
          </p>
        </div>
      </div>

      <div class="lg:col-span-8">
        <ul v-if="data.items.length" class="divide-y divide-stone-200" :aria-busy="loading">
          <li v-for="r in data.items" :key="r.id" class="py-6 first:pt-0 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <StarRating :value="r.rating" :show-value="false" />
              <span class="label">{{ r.author }} · {{ formatDate(r.created_at) }}</span>
            </div>
            <h3 v-if="r.title" class="font-semibold text-stone-900">{{ r.title }}</h3>
            <p class="text-sm text-stone-700 leading-relaxed whitespace-pre-line break-words">{{ r.body }}</p>
            <ul v-if="r.images.length" class="flex flex-wrap gap-2">
              <li v-for="(url, i) in r.images" :key="url">
                <button type="button" class="block cursor-zoom-in" :aria-label="`Ampliar foto ${i + 1} de ${r.images.length} da avaliação de ${r.author}`" @click="open(r.images, i, r.author)">
                  <img :src="url" :alt="`Foto ${i + 1} da avaliação de ${r.author}`" loading="lazy" class="w-20 h-20 object-cover rounded border border-stone-200" />
                </button>
              </li>
            </ul>
            <div v-if="r.owner_reply" class="bg-stone-100 border-l-2 border-red-700 p-3 text-sm text-stone-700">
              <span class="label block mb-1">Resposta da loja</span>
              <p class="whitespace-pre-line break-words">{{ r.owner_reply }}</p>
            </div>
          </li>
        </ul>
        <p v-else-if="data.summary.count > 0" class="text-sm text-stone-500 py-6">Nenhuma avaliação nesta página.</p>

        <nav v-if="pages > 1" class="flex items-center justify-between gap-3 pt-6 border-t border-stone-200" aria-label="Páginas de avaliações">
          <button type="button" class="btn btn--sm" :disabled="page <= 1 || loading" @click="page--">← Anterior</button>
          <span class="label">Página {{ page }} de {{ pages }}</span>
          <button type="button" class="btn btn--sm" :disabled="page >= pages || loading" @click="page++">Próxima →</button>
        </nav>
      </div>
    </div>

    <ImageLightbox
      :images="lightbox.images"
      :index="lightbox.index"
      :alt="lightbox.alt"
      @close="lightbox.index = null"
      @update:index="lightbox.index = $event"
    />
  </section>
</template>
