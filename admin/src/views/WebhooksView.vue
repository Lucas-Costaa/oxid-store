<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import {
  apiRequest,
  type CreatedWebhookSubscription,
  type Paginated,
  type WebhookDeliveryView,
  type WebhookSubscriptionView,
} from '../lib/api'
import { formatDateTime, t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import PagerBar from '../components/PagerBar.vue'
import { confirmDanger } from '../lib/confirm'

const DOMAIN_EVENTS = [
  'order.created',
  'order.paid',
  'order.status_changed',
  'order.canceled',
  'stock.changed',
  'product.created',
  'product.updated',
  'product.deleted',
  'customer.created',
  'customer.deleted',
  'shipment.updated',
  'return.requested',
  'return.updated',
  'refund.updated',
  'invoice.updated',
] as const

const DELIVERY_STATUSES = ['delivered', 'retrying', 'pending', 'processing', 'failed'] as const

const subscriptions = ref<WebhookSubscriptionView[]>([])
const deliveries = ref<WebhookDeliveryView[]>([])
const deliveriesPage = ref(1)
const deliveriesPerPage = 20
const deliveriesTotal = ref(0)
const filterSubId = ref('')
const filterStatus = ref('')

const loadingSubs = ref(true)
const loadingDeliveries = ref(true)
const submitting = ref(false)
const busyId = ref('')
const copied = ref(false)
const revealedSecret = ref<CreatedWebhookSubscription | null>(null)

const { error, feedback, showError, showSuccess, clear } = useFeedback()

const form = reactive({
  url: '',
  description: '',
  events: ['order.created', 'order.paid'] as string[],
})

function toggleEvent(ev: string) {
  if (ev === '*') {
    form.events = form.events.includes('*') ? [] : ['*']
    return
  }
  const withoutWildcard = form.events.filter((e) => e !== '*')
  const idx = withoutWildcard.indexOf(ev)
  if (idx >= 0) withoutWildcard.splice(idx, 1)
  else withoutWildcard.push(ev)
  form.events = withoutWildcard
}

async function copySecret(secret: string) {
  try {
    await navigator.clipboard.writeText(secret)
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 1800)
  } catch {
    // ignore clipboard failures
  }
}

async function loadSubscriptions() {
  loadingSubs.value = true
  try {
    subscriptions.value = await apiRequest<WebhookSubscriptionView[]>('/api/v1/admin/webhooks')
  } catch (err) {
    showError(err)
  } finally {
    loadingSubs.value = false
  }
}

async function loadDeliveries(page = deliveriesPage.value) {
  loadingDeliveries.value = true
  deliveriesPage.value = page
  try {
    const params = new URLSearchParams({
      page: String(page),
      per_page: String(deliveriesPerPage),
    })
    if (filterSubId.value) params.set('subscription_id', filterSubId.value)
    if (filterStatus.value) params.set('status', filterStatus.value)

    const res = await apiRequest<Paginated<WebhookDeliveryView>>(
      `/api/v1/admin/webhooks/deliveries?${params.toString()}`,
    )
    deliveries.value = res.items
    deliveriesTotal.value = res.total
  } catch (err) {
    showError(err)
  } finally {
    loadingDeliveries.value = false
  }
}

async function createWebhook() {
  clear()
  submitting.value = true
  try {
    const res = await apiRequest<CreatedWebhookSubscription>('/api/v1/admin/webhooks', {
      method: 'POST',
      body: JSON.stringify({
        url: form.url,
        description: form.description || undefined,
        events: form.events,
      }),
    })
    revealedSecret.value = res
    form.url = ''
    form.description = ''
    await loadSubscriptions()
    showSuccess(t('webhooks.created', { url: res.subscription.url }))
  } catch (err) {
    showError(err)
  } finally {
    submitting.value = false
  }
}

async function toggleActive(sub: WebhookSubscriptionView) {
  clear()
  busyId.value = sub.id
  try {
    await apiRequest<WebhookSubscriptionView>(`/api/v1/admin/webhooks/${sub.id}`, {
      method: 'PATCH',
      body: JSON.stringify({ is_active: !sub.is_active }),
    })
    await loadSubscriptions()
    showSuccess(t('webhooks.toggled'))
  } catch (err) {
    showError(err)
  } finally {
    busyId.value = ''
  }
}

async function sendTest(sub: WebhookSubscriptionView) {
  clear()
  busyId.value = sub.id
  try {
    const res = await apiRequest<WebhookDeliveryView>(`/api/v1/admin/webhooks/${sub.id}/test`, {
      method: 'POST',
    })
    await loadDeliveries(1)
    if (res.status === 'delivered') {
      showSuccess(t('webhooks.testOk', { status: res.response_status ?? 200 }))
    } else {
      showError(t('webhooks.testFail', { reason: res.last_error || `HTTP ${res.response_status ?? '?'}` }))
    }
  } catch (err) {
    showError(err)
  } finally {
    busyId.value = ''
  }
}

async function rotateSecret(sub: WebhookSubscriptionView) {
  if (!await confirmDanger(t('webhooks.confirmRotate', { url: sub.url }))) return
  clear()
  busyId.value = sub.id
  try {
    const res = await apiRequest<CreatedWebhookSubscription>(
      `/api/v1/admin/webhooks/${sub.id}/rotate-secret`,
      { method: 'POST' },
    )
    revealedSecret.value = res
    await loadSubscriptions()
    showSuccess(t('webhooks.rotated', { url: sub.url }))
  } catch (err) {
    showError(err)
  } finally {
    busyId.value = ''
  }
}

async function deleteWebhook(sub: WebhookSubscriptionView) {
  if (!await confirmDanger(t('webhooks.confirmDelete', { url: sub.url }))) return
  clear()
  busyId.value = sub.id
  try {
    await apiRequest(`/api/v1/admin/webhooks/${sub.id}`, { method: 'DELETE' })
    if (filterSubId.value === sub.id) filterSubId.value = ''
    await Promise.all([loadSubscriptions(), loadDeliveries(1)])
    showSuccess(t('webhooks.deleted'))
  } catch (err) {
    showError(err)
  } finally {
    busyId.value = ''
  }
}

async function redeliver(delivery: WebhookDeliveryView) {
  clear()
  busyId.value = delivery.id
  try {
    const res = await apiRequest<WebhookDeliveryView>(
      `/api/v1/admin/webhooks/deliveries/${delivery.id}/redeliver`,
      { method: 'POST' },
    )
    await loadDeliveries(1)
    showSuccess(t('webhooks.redelivered', { status: t(`webhooks.status.${res.status}`) }))
  } catch (err) {
    showError(err)
  } finally {
    busyId.value = ''
  }
}

function deliveryStatusClass(status: string): string {
  if (status === 'delivered') return 'status--on'
  if (status === 'failed') return 'status--off'
  return ''
}

onMounted(async () => {
  await Promise.all([loadSubscriptions(), loadDeliveries(1)])
})
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="label" style="margin-bottom: 8px">{{ t('webhooks.eyebrow') }}</div>
        <h1 class="display display--md">{{ t('nav.webhooks') }}</h1>
        <p class="muted" style="margin: 6px 0 0; font-size: 13px">{{ t('webhooks.subtitle') }}</p>
      </div>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <!-- Segredo recém-gerado (exibido 1 única vez) -->
    <section
      v-if="revealedSecret"
      class="card"
      style="border-color: var(--color-primary); display: grid; gap: 12px"
    >
      <div class="card__head" style="margin-bottom: 0">
        <span style="color: var(--color-primary)">{{ t('webhooks.createdSecretTitle') }}</span>
        <div class="ob-row" style="gap: 8px">
          <button
            type="button"
            class="btn btn--primary btn--sm"
            @click="copySecret(revealedSecret.signing_secret)"
          >
            {{ copied ? t('common.copied') : t('webhooks.copySecret') }}
          </button>
          <button type="button" class="btn btn--ghost btn--sm" @click="revealedSecret = null">
            {{ t('webhooks.dismiss') }}
          </button>
        </div>
      </div>
      <div class="muted" style="font-size: 13px">{{ t('webhooks.createdSecretHint') }}</div>
      <pre
        class="mono"
        style="
          margin: 0;
          padding: 14px;
          background: var(--color-surface2);
          border: 1px solid var(--color-hairline-strong);
          border-radius: var(--radius-control);
          font-size: 13px;
          word-break: break-all;
        "
      >{{ revealedSecret.signing_secret }}</pre>
    </section>

    <div class="bento">
      <!-- Criar assinatura -->
      <section class="card col-12" style="display: grid; gap: 16px">
        <div class="card__head" style="margin-bottom: 0"><span>{{ t('webhooks.newCard') }}</span></div>
        <form style="display: grid; gap: 16px" @submit.prevent="createWebhook">
          <div class="bento" style="gap: 16px">
            <div class="field-wrap col-7">
              <label class="label" for="wh-url">{{ t('webhooks.url') }}</label>
              <input
                id="wh-url"
                v-model="form.url"
                type="url"
                required
                :placeholder="t('webhooks.urlPh')"
                class="field"
              />
            </div>
            <div class="field-wrap col-5">
              <label class="label" for="wh-desc">{{ t('webhooks.description') }}</label>
              <input
                id="wh-desc"
                v-model="form.description"
                :placeholder="t('webhooks.descriptionPh')"
                class="field"
              />
            </div>
          </div>

          <div class="field-wrap" role="group" aria-labelledby="wh-events-label">
            <span id="wh-events-label" class="label">{{ t('webhooks.events') }}</span>
            <div class="ob-row" style="gap: 8px; flex-wrap: wrap">
              <button
                type="button"
                class="tag"
                :class="{ 'tag--primary': form.events.includes('*') }"
                style="cursor: pointer; background: transparent"
                :aria-pressed="form.events.includes('*')"
                @click="toggleEvent('*')"
              >
                {{ form.events.includes('*') ? '✓ ' : '+ ' }}{{ t('webhooks.allEvents') }}
              </button>
              <button
                v-for="ev in DOMAIN_EVENTS"
                :key="ev"
                type="button"
                class="tag mono"
                :class="{ 'tag--primary': form.events.includes(ev) }"
                style="cursor: pointer; background: transparent"
                :aria-pressed="form.events.includes(ev)"
                @click="toggleEvent(ev)"
              >
                {{ form.events.includes(ev) ? '✓ ' : '+ ' }}{{ ev }}
              </button>
            </div>
          </div>

          <div>
            <button
              type="submit"
              class="btn btn--primary"
              :disabled="submitting || form.events.length === 0"
            >
              {{ t('webhooks.create') }}
            </button>
          </div>
        </form>
      </section>

      <!-- Lista de assinaturas -->
      <section class="card col-12">
        <div class="card__head">
          <span>{{ t('webhooks.listCard') }}</span>
          <span>{{ subscriptions.length }} {{ t('common.records') }}</span>
        </div>

        <div v-if="loadingSubs" class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
        <p v-else-if="subscriptions.length === 0" class="muted">{{ t('webhooks.empty') }}</p>

        <table v-else class="table">
          <thead>
            <tr>
              <th>{{ t('webhooks.colEndpoint') }}</th>
              <th>{{ t('webhooks.colEvents') }}</th>
              <th>{{ t('webhooks.colSecret') }}</th>
              <th>{{ t('webhooks.colStatus') }}</th>
              <th class="num">{{ t('webhooks.colActions') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="sub in subscriptions" :key="sub.id">
              <td>
                <div class="mono" style="font-size: 13px; word-break: break-all">{{ sub.url }}</div>
                <div v-if="sub.description" class="muted" style="font-size: 12px">{{ sub.description }}</div>
              </td>
              <td>
                <div class="ob-row" style="gap: 6px; flex-wrap: wrap">
                  <span v-for="ev in sub.events" :key="ev" class="tag mono">{{ ev }}</span>
                </div>
              </td>
              <td class="mono muted" style="font-size: 12px">{{ sub.secret_prefix }}…</td>
              <td>
                <button
                  type="button"
                  class="status"
                  :class="sub.is_active ? 'status--on' : 'status--off'"
                  style="cursor: pointer; background: transparent; border: none; padding: 0"
                  :disabled="busyId === sub.id"
                  @click="toggleActive(sub)"
                >
                  {{ sub.is_active ? t('common.active') : t('common.inactive') }}
                </button>
              </td>
              <td class="num">
                <div class="ob-row" style="gap: 6px; justify-content: flex-end; flex-wrap: nowrap">
                  <button
                    type="button"
                    class="btn btn--sm"
                    :disabled="busyId === sub.id"
                    @click="sendTest(sub)"
                  >
                    {{ t('webhooks.sendTest') }}
                  </button>
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm"
                    :disabled="busyId === sub.id"
                    @click="rotateSecret(sub)"
                  >
                    {{ t('webhooks.rotateSecret') }}
                  </button>
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm"
                    :disabled="busyId === sub.id"
                    @click="deleteWebhook(sub)"
                  >
                    {{ t('common.delete') }}
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </section>

      <!-- Log de entregas -->
      <section class="card col-12">
        <div class="card__head">
          <span>{{ t('webhooks.deliveriesCard') }}</span>
          <div class="ob-row" style="gap: 8px; flex-wrap: wrap">
            <select
              v-model="filterSubId"
              class="field"
              style="width: auto; min-width: 180px; padding: 6px 10px; font-size: 12px"
              :aria-label="t('webhooks.filterSub')"
              @change="loadDeliveries(1)"
            >
              <option value="">{{ t('webhooks.allSubs') }}</option>
              <option v-for="sub in subscriptions" :key="sub.id" :value="sub.id">
                {{ sub.description || sub.url }}
              </option>
            </select>

            <select
              v-model="filterStatus"
              class="field"
              style="width: auto; min-width: 140px; padding: 6px 10px; font-size: 12px"
              :aria-label="t('webhooks.filterStatus')"
              @change="loadDeliveries(1)"
            >
              <option value="">{{ t('common.all') }}</option>
              <option v-for="st in DELIVERY_STATUSES" :key="st" :value="st">
                {{ t(`webhooks.status.${st}`) }}
              </option>
            </select>

            <button type="button" class="btn" @click="loadDeliveries(deliveriesPage)">
              {{ t('webhooks.refresh') }}
            </button>
          </div>
        </div>

        <div v-if="loadingDeliveries" class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
        <p v-else-if="deliveries.length === 0" class="muted">{{ t('webhooks.noDeliveries') }}</p>

        <template v-else>
          <table class="table">
            <thead>
              <tr>
                <th>{{ t('webhooks.colEvent') }}</th>
                <th>{{ t('webhooks.colDeliveryStatus') }}</th>
                <th>{{ t('webhooks.colHttp') }}</th>
                <th>{{ t('webhooks.colAttempts') }}</th>
                <th>{{ t('webhooks.colCreated') }}</th>
                <th>{{ t('webhooks.colError') }}</th>
                <th class="num">{{ t('webhooks.colActions') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="d in deliveries" :key="d.id">
                <td>
                  <div class="mono" style="font-size: 13px">{{ d.event_type }}</div>
                  <div class="mono muted" style="font-size: 11px" :title="d.event_id">
                    {{ d.event_id.slice(0, 8) }}…
                  </div>
                </td>
                <td>
                  <span class="status" :class="deliveryStatusClass(d.status)">
                    {{ t(`webhooks.status.${d.status}`) }}
                  </span>
                </td>
                <td class="mono">{{ d.response_status ?? '—' }}</td>
                <td class="mono">{{ d.attempts }} / {{ d.max_attempts }}</td>
                <td class="mono muted" style="font-size: 12px">{{ formatDateTime(d.created_at) }}</td>
                <td class="muted" style="font-size: 12px; max-width: 280px; word-break: break-word">
                  {{ d.last_error || d.response_body || '—' }}
                </td>
                <td class="num">
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm"
                    :disabled="busyId === d.id"
                    @click="redeliver(d)"
                  >
                    {{ t('webhooks.redeliver') }}
                  </button>
                </td>
              </tr>
            </tbody>
          </table>

          <PagerBar
            :page="deliveriesPage"
            :per-page="deliveriesPerPage"
            :total="deliveriesTotal"
            @update:page="loadDeliveries"
          />
        </template>
      </section>

      <div class="col-12 cross" aria-hidden="true">+ + + + + + + + + + + +</div>
    </div>
  </div>
</template>
