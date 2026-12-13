import { computed } from 'vue'
import { api, ApiError, storeSettings } from './api'

/** Reviews exist only when the owner turned them on in the Admin. Off: the theme shows nothing. */
export const reviewsOn = computed(() => storeSettings.value?.reviews_enabled === true)

export const BODY_MIN = 10
export const BODY_MAX = 2000
export const TITLE_MAX = 120
export const MAX_PHOTOS = 3
export const MAX_PHOTO_BYTES = 5 * 1024 * 1024
export const PHOTO_TYPES = ['image/jpeg', 'image/png', 'image/webp', 'image/gif']

export interface ReviewSummary {
  average: number | null
  count: number
  histogram: Record<string, number>
}

export interface PublicReview {
  id: string
  rating: number
  title: string | null
  body: string
  author: string
  images: string[]
  owner_reply: string | null
  created_at: string
}

export interface ReviewPage {
  summary: ReviewSummary
  items: PublicReview[]
  page: number
  per_page: number
  total: number
}

export interface OwnReview {
  id: string
  product_id: string
  rating: number
  title: string | null
  body: string
  status: 'pending' | 'approved' | 'rejected'
  owner_reply: string | null
  images: { id: string; url: string; position: number }[]
  created_at: string
  updated_at: string
}

export interface Eligibility {
  enabled: boolean
  eligible: boolean
  reason: 'ok' | 'not_purchased' | 'already_reviewed' | 'disabled'
  review: OwnReview | null
}

export interface ReviewInput {
  rating: number
  title?: string
  body: string
}

const base = (slug: string) => `/api/v1/storefront/products/${encodeURIComponent(slug)}/reviews`

/** The public list. A 404 means reviews are off: the caller treats it as "show nothing". */
export function listReviews(slug: string, page = 1, perPage = 6): Promise<ReviewPage> {
  return api<ReviewPage>(`${base(slug)}?page=${page}&per_page=${perPage}`)
}

export function getEligibility(slug: string): Promise<Eligibility> {
  return api<Eligibility>(`${base(slug)}/eligibility`)
}

export function createReview(slug: string, input: ReviewInput): Promise<OwnReview> {
  return api<OwnReview>(base(slug), { method: 'POST', body: JSON.stringify(input) })
}

export function updateReview(id: string, input: Partial<ReviewInput>): Promise<OwnReview> {
  return api<OwnReview>(`/api/v1/storefront/reviews/${id}`, {
    method: 'PATCH',
    body: JSON.stringify(input),
  })
}

export function deleteReview(id: string): Promise<void> {
  return api<void>(`/api/v1/storefront/reviews/${id}`, { method: 'DELETE' })
}

export function uploadReviewImage(id: string, file: File): Promise<OwnReview> {
  const form = new FormData()
  form.append('file', file)
  return api<OwnReview>(`/api/v1/storefront/reviews/${id}/images`, { method: 'POST', body: form })
}

export function deleteReviewImage(id: string, imageId: string): Promise<OwnReview> {
  return api<OwnReview>(`/api/v1/storefront/reviews/${id}/images/${imageId}`, { method: 'DELETE' })
}

/** Why a photo is refused before the upload, or an empty string when it is fine. */
export function photoProblem(file: File): string {
  if (!PHOTO_TYPES.includes(file.type)) return `${file.name}: use JPEG, PNG, WebP ou GIF.`
  if (file.size > MAX_PHOTO_BYTES) return `${file.name}: a foto passa de 5 MB.`
  return ''
}

/** A friendly sentence for the write errors the server documents (403, 404, 409, 429). */
export function reviewErrorText(err: unknown): string {
  if (err instanceof ApiError) {
    if (err.status === 403) return 'Só quem recebeu este produto pode avaliar.'
    if (err.status === 404) return 'As avaliações estão desligadas nesta loja.'
    if (err.status === 409) return 'Você já avaliou este produto.'
    if (err.status === 429) return 'Muitas tentativas. Espere um pouco e tente de novo.'
  }
  return err instanceof Error && err.message ? err.message : 'Não foi possível salvar a avaliação.'
}

/** "4,5" in the store's locale. */
export function formatRating(value: number): string {
  const locale = storeSettings.value?.default_locale || 'pt-BR'
  return value.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })
}
