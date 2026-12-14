<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { apiRequest, formatCents } from '../lib/api'
import { formatDateTime, statusLabel, t } from '../lib/i18n'
import { confirmStatusChange, orderCustomer, ORDER_STATUSES, type AdminOrder } from '../lib/orderStatus'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import OrderMessages from '../components/OrderMessages.vue'
import OrderAfterSales from '../components/OrderAfterSales.vue'
import OrderDownloads from '../components/OrderDownloads.vue'
import OrderInvoice from '../components/OrderInvoice.vue'
import EntityAuditHistory from '../components/EntityAuditHistory.vue'

const route = useRoute()
const order = ref<AdminOrder | null>(null)
const loading = ref(true)
const { error, feedback, showError, showSuccess, clear } = useFeedback()
const copiedPix = ref(false)
const externalIdInput = ref('')
const savingExtId = ref(false)
const historyRef = ref<InstanceType<typeof EntityAuditHistory> | null>(null)

const customer = computed(() => (order.value ? orderCustomer(order.value) : { name: '', email: '' }))

const costSummary = computed(() => {
  if (!order.value) return null
  const items = order.value.items
  if (!items.length || !items.some((i) => i.unit_cost_cents !== null && i.unit_cost_cents !== undefined)) {
    return null
  }
  const totalCost = items.reduce((sum, i) => sum + (i.unit_cost_cents ?? 0) * i.quantity, 0)
  const margin = order.value.subtotal_cents - order.value.discount_cents - totalCost
  return { totalCost, margin }
})

function humanize(key: string): string {
  const text = key.replace(/_/g, ' ')
  return text.charAt(0).toUpperCase() + text.slice(1)
}

const shippingEntries = computed(() => {
  if (!order.value || !order.value.shipping_address) return []
  return Object.entries(order.value.shipping_address)
})

const pixCopyPaste = computed(() => {
  const payload = order.value?.payment_payload
  if (!payload) return null
  const val = payload.copy_paste
  return typeof val === 'string' && val.length > 0 ? val : null
})

/** Updates the page in place, without the full loading state. */
async function refreshStatus() {
  try {
    order.value = await apiRequest<AdminOrder>(`/api/v1/admin/orders/${String(route.params.id)}`)
    historyRef.value?.reload()
  } catch (err) {
    showError(err)
  }
}

async function loadOrder() {
  loading.value = true
  clear()
  try {
    const id = String(route.params.id)
    const data = await apiRequest<AdminOrder>(`/api/v1/admin/orders/${id}`)
    order.value = data
    externalIdInput.value = data.external_id || ''
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function invoiceSaved() {
  clear()
  await refreshStatus()
  showSuccess(t('invoice.saved'))
}

async function saveExternalId() {
  if (!order.value) return
  savingExtId.value = true
  clear()
  try {
    const updated = await apiRequest<AdminOrder>(`/api/v1/admin/orders/${order.value.id}`, {
      method: 'PATCH',
      body: JSON.stringify({ external_id: externalIdInput.value }),
    })
    order.value = updated
    externalIdInput.value = updated.external_id || ''
    showSuccess(t('orderDetail.externalIdSaved'))
    historyRef.value?.reload()
  } catch (err) {
    showError(err)
  } finally {
    savingExtId.value = false
  }
}

async function changeStatus(event: Event) {
  if (!order.value) return
  const select = event.target as HTMLSelectElement
  const newStatus = select.value
  if (!(await confirmStatusChange(order.value.status, newStatus))) {
    select.value = order.value.status
    return
  }
  clear()
  try {
    order.value = await apiRequest<AdminOrder>(`/api/v1/admin/orders/${order.value.id}/status`, {
      method: 'PATCH',
      body: JSON.stringify({ status: newStatus }),
    })
    historyRef.value?.reload()
    showSuccess(t('orders.statusUpdated', { status: statusLabel(newStatus) }))
  } catch (err) {
    select.value = order.value.status
    showError(err)
  }
}

async function copyPix() {
  if (!pixCopyPaste.value) return
  try {
    await navigator.clipboard.writeText(pixCopyPaste.value)
    copiedPix.value = true
    setTimeout(() => {
      copiedPix.value = false
    }, 2000)
  } catch {
    // fallback silencioso
  }
}

onMounted(loadOrder)
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="ob-row" style="margin-bottom: 10px">
          <router-link to="/orders" class="btn btn--ghost btn--sm" style="padding-left: 0">
            {{ t('common.back') }}
          </router-link>
          <span class="label">{{ t('orderDetail.eyebrow') }}</span>
        </div>
        <h1 class="display display--md">
          {{ order ? order.order_number : '...' }}
        </h1>
      </div>

      <div v-if="order" class="ob-row">
        <span
          class="status"
          :class="{ 'status--on': order.status === 'paid' || order.status === 'delivered' }"
        >
          {{ statusLabel(order.status) }}
        </span>
        <select
          :value="order.status"
          class="field"
          style="width: auto; min-width: 200px"
          :aria-label="t('orders.changeStatus', { order: order.order_number })"
          @change="changeStatus"
        >
          <option v-for="s in ORDER_STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
        </select>
      </div>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <div v-if="loading" class="card">
      <div class="card__head"><span>{{ t('common.loading') }}</span><span>...</span></div>
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <div v-else-if="order" class="bento">
      <OrderMessages :key="order.id" :order-id="order.id" :style="order.awaiting_reply ? 'order: -1' : 'order: 1'" />

      <!-- Resumo Financeiro -->
      <section class="card col-5">
        <div class="card__head"><span>{{ t('orderDetail.summary') }}</span></div>
        <div class="num-xl">{{ formatCents(order.total_cents) }}</div>
        <ul class="list" style="margin-top: 20px">
          <li>
            <span class="muted">{{ t('orderDetail.subtotal') }}</span>
            <span class="mono">{{ formatCents(order.subtotal_cents) }}</span>
          </li>
          <li>
            <span class="muted">{{ t('orderDetail.shipping') }}</span>
            <span class="mono">{{ formatCents(order.shipping_cents) }}</span>
          </li>
          <li>
            <span class="muted">{{ t('orderDetail.discount') }}</span>
            <span class="mono">- {{ formatCents(order.discount_cents) }}</span>
          </li>
          <li v-if="(order.installment_fee_cents ?? 0) > 0">
            <span class="muted">{{ t('orderDetail.installmentFee') }} ({{ order.installments }}x)</span>
            <span class="mono">{{ formatCents(order.installment_fee_cents ?? 0) }}</span>
          </li>
          <li>
            <span style="font-weight: 500">{{ t('orderDetail.total') }}</span>
            <span class="mono" style="color: var(--color-primary)">{{ formatCents(order.total_cents) }}</span>
          </li>
          <template v-if="costSummary">
            <li>
              <span class="muted">{{ t('orderDetail.costTotal') }}</span>
              <span class="mono">{{ formatCents(costSummary.totalCost) }}</span>
            </li>
            <li>
              <span class="muted">{{ t('orderDetail.grossMargin') }}</span>
              <span class="mono">{{ formatCents(costSummary.margin) }}</span>
            </li>
          </template>
        </ul>

        <form class="ext-id-form" @submit.prevent="saveExternalId">
          <div class="field-wrap">
            <label class="label" for="order-ext-id">{{ t('orderDetail.integrationExternalId') }}</label>
            <div class="ob-row" style="gap: 8px; flex-wrap: nowrap">
              <input id="order-ext-id" v-model="externalIdInput" maxlength="120" class="field mono" />
              <button type="submit" :disabled="savingExtId" class="btn btn--sm">
                {{ savingExtId ? t('ax.saving') : t('common.save') }}
              </button>
            </div>
          </div>
        </form>
      </section>

      <!-- Metadados & Endereço -->
      <section class="card col-7">
        <div class="card__head"><span>{{ t('orderDetail.shippingCard') }}</span></div>
        <ul class="list">
          <li>
            <span class="muted">{{ t('orderDetail.createdAt') }}</span>
            <span class="mono">{{ formatDateTime(order.created_at) }}</span>
          </li>
          <li>
            <span class="muted">{{ t('orderDetail.updatedAt') }}</span>
            <span class="mono">{{ formatDateTime(order.updated_at) }}</span>
          </li>
          <li v-if="order.reservation_expires_at">
            <span class="muted">{{ t('orderDetail.reservationExpires') }}</span>
            <span class="mono" style="color: var(--color-primary)">
              {{ formatDateTime(order.reservation_expires_at) }}
            </span>
          </li>
          <li>
            <span class="muted">{{ t('orderDetail.customer') }}</span>
            <span v-if="order.customer_id" style="text-align: right">
              <router-link :to="`/customers/${order.customer_id}`" style="color: var(--color-white)">
                {{ customer.name || customer.email || t('orderDetail.customerProfile') }}
              </router-link>
              <span v-if="customer.name && customer.email" class="muted mono" style="display: block; font-size: 12px">
                {{ customer.email }}
              </span>
            </span>
            <span v-else style="text-align: right">
              {{ customer.name || customer.email || t('orderDetail.guest') }}
              <span v-if="customer.name && customer.email" class="muted mono" style="display: block; font-size: 12px">
                {{ customer.email }}
              </span>
            </span>
          </li>
          <template v-if="shippingEntries.length > 0">
            <li v-for="[k, v] in shippingEntries" :key="k">
              <span class="muted">{{ humanize(k) }}</span>
              <span class="mono">{{ typeof v === 'object' ? JSON.stringify(v) : String(v) }}</span>
            </li>
          </template>
          <li v-else>
            <span class="muted">{{ t('orderDetail.noShipping') }}</span>
          </li>
        </ul>
      </section>

      <!-- Itens do Pedido -->
      <section class="card col-12">
        <div class="card__head">
          <span>{{ t('orderDetail.itemsCard') }}</span>
          <span>{{ order.items.length }} {{ t('common.items') }}</span>
        </div>

        <div style="overflow-x: auto">
        <table class="table">
          <thead>
            <tr>
              <th>{{ t('prod.colSku') }}</th>
              <th>{{ t('prod.colVariant') }}</th>
              <th class="num">{{ t('orderDetail.colQty') }}</th>
              <th class="num">{{ t('orderDetail.colUnitCost') }}</th>
              <th class="num">{{ t('orderDetail.colUnitPrice') }}</th>
              <th class="num">{{ t('orderDetail.colLineTotal') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in order.items" :key="item.id">
              <td class="mono">{{ item.sku_snapshot }}</td>
              <td>{{ item.title_snapshot }}</td>
              <td class="num">{{ item.quantity }}</td>
              <td class="num muted">
                {{ item.unit_cost_cents !== null && item.unit_cost_cents !== undefined ? formatCents(item.unit_cost_cents) : '—' }}
              </td>
              <td class="num">{{ formatCents(item.unit_price_cents) }}</td>
              <td class="num">{{ formatCents(item.unit_price_cents * item.quantity) }}</td>
            </tr>
          </tbody>
        </table>
        </div>
      </section>

      <!-- Pagamento & Gateway -->
      <section class="card col-12">
        <div class="card__head"><span>{{ t('orderDetail.paymentCard') }}</span></div>
        <ul class="list" style="margin-bottom: 18px">
          <li>
            <span class="muted">{{ t('orderDetail.gateway') }}</span>
            <span class="tag">{{ order.payment_plugin_id || '—' }}</span>
          </li>
          <li>
            <span class="muted">{{ t('orderDetail.externalId') }}</span>
            <span class="mono">{{ order.payment_external_id || '—' }}</span>
          </li>
        </ul>

        <div v-if="pixCopyPaste" style="margin-bottom: 18px">
          <div class="ob-row" style="justify-content: space-between; margin-bottom: 8px">
            <span class="label">{{ t('orderDetail.pixCode') }}</span>
            <button type="button" class="btn btn--sm" @click="copyPix">
              {{ copiedPix ? t('common.copied') : t('common.copy') }}
            </button>
          </div>
          <pre
            class="mono"
            style="
              margin: 0;
              padding: 14px;
              background: var(--color-surface2);
              border: 1px solid var(--color-hairline);
              border-radius: var(--radius-control);
              font-size: 12px;
              white-space: pre-wrap;
              word-break: break-all;
            "
          >{{ pixCopyPaste }}</pre>
        </div>

        <details>
          <summary class="label" style="cursor: pointer">{{ t('orderDetail.rawPayload') }}</summary>
          <pre
            class="mono"
            style="
              margin: 12px 0 0;
              padding: 16px;
              background: var(--color-surface2);
              border: 1px solid var(--color-hairline);
              border-radius: var(--radius-control);
              font-size: 12px;
              overflow-x: auto;
            "
          >{{ JSON.stringify(order.payment_payload, null, 2) }}</pre>
        </details>
      </section>

      <OrderInvoice
        v-if="order.status !== 'pending_payment'"
        :order-id="order.id"
        :invoice="order.invoice"
        @saved="invoiceSaved"
        @error="showError"
      />

      <OrderDownloads :key="`${order.id}-${order.status}`" :order-id="order.id" />

      <section
        v-if="order.license_keys && order.license_keys.length > 0"
        class="card col-12"
        style="display: grid; gap: 12px"
      >
        <div class="card__head" style="margin-bottom: 0">
          <span>{{ t('lic.orderTitle') }}</span>
          <span class="tag mono">{{ order.license_keys.length }}</span>
        </div>
        <ul class="list">
          <li v-for="k in order.license_keys" :key="k.id" style="flex-wrap: wrap; gap: 10px">
            <div>
              <div class="mono" style="color: var(--color-white)">{{ k.key }}</div>
              <div class="muted" style="font-size: 12px">{{ k.product_title }}</div>
            </div>
            <span v-if="k.revoked" class="tag">{{ t('lic.revoked') }}</span>
          </li>
        </ul>
      </section>

      <!-- Reloads when the status changes, and tells the page when a shipment moves the order. -->
      <OrderAfterSales :key="`${order.id}-${order.status}`" :order-id="order.id" :order-status="order.status" :total-cents="order.total_cents" @changed="refreshStatus" />

      <EntityAuditHistory
        ref="historyRef"
        entity-type="order"
        :entity-ids="[order.id]"
        :title="t('audit.orderHistory')"
      />
    </div>
  </div>
</template>

<style scoped>
.ext-id-form { margin-top: 18px; padding-top: 14px; border-top: 1px solid var(--color-hairline); }
</style>
