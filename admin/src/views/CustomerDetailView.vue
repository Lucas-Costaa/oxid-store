<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { useRoute } from 'vue-router'
import { apiRequest, formatCents, type CustomerDetail, isOwner } from '../lib/api'
import { formatDateTime, statusLabel, t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import PluginPanel, { type Panel } from '../components/PluginPanel.vue'

const route = useRoute()
const customer = ref<CustomerDetail | null>(null)
const loading = ref(true)
const saving = ref(false)
type Tab = string
const tab = ref<Tab>('summary')
const panels = ref<Panel[]>([])
const deleteConfirm = ref('')
const { error, feedback, showError, showSuccess, clear } = useFeedback()

const form = reactive({
  name: '',
  document: '',
  phone: '',
  external_id: '',
})

function syncForm(c: CustomerDetail) {
  form.name = c.name
  form.document = c.document || ''
  form.phone = c.phone || ''
  form.external_id = c.external_id || ''
}

const panelTabKey = (p: Panel) => `plugin:${p.plugin_slug}:${p.title}`
const activePanel = () => panels.value.find((p) => panelTabKey(p) === tab.value)

async function loadPanels(id: string) {
  try {
    panels.value = await apiRequest<Panel[]>(`/api/v1/admin/customers/${id}/panels`)
  } catch {
    panels.value = []
  }
}

async function loadCustomer() {
  loading.value = true
  clear()
  try {
    const id = String(route.params.id)
    const data = await apiRequest<CustomerDetail>(`/api/v1/admin/customers/${id}`)
    customer.value = data
    syncForm(data)
    void loadPanels(id)
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function saveCustomer() {
  if (!customer.value) return
  saving.value = true
  clear()
  try {
    const updated = await apiRequest<CustomerDetail>(`/api/v1/admin/customers/${customer.value.id}`, {
      method: 'PATCH',
      body: JSON.stringify({
        name: form.name,
        document: form.document,
        phone: form.phone,
        external_id: form.external_id,
      }),
    })
    customer.value = updated
    syncForm(updated)
    showSuccess(t('customers.saved'))
  } catch (err) {
    showError(err)
  } finally {
    saving.value = false
  }
}

async function toggleActive() {
  if (!customer.value) return
  const wasActive = customer.value.is_active
  clear()
  try {
    await apiRequest(`/api/v1/admin/customers/${customer.value.id}/toggle`, {
      method: 'PATCH',
      body: JSON.stringify({ is_active: !wasActive }),
    })
    await loadCustomer()
    showSuccess(t(wasActive ? 'customers.deactivated' : 'customers.activated', { name: customer.value?.name ?? '' }))
  } catch (err) {
    showError(err)
  }
}

async function exportData() {
  if (!customer.value) return
  clear()
  try {
    const data = await apiRequest<unknown>(`/api/v1/admin/customers/${customer.value.id}/export`)
    const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' }))
    const link = document.createElement('a')
    link.href = url
    link.download = `customer-${customer.value.id}.json`
    link.click()
    URL.revokeObjectURL(url)
  } catch (err) {
    showError(err)
  }
}

async function deletePersonalData() {
  if (!customer.value || deleteConfirm.value.trim().toLowerCase() !== customer.value.email.toLowerCase()) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/customers/${customer.value.id}/anonymize`, { method: 'POST' })
    deleteConfirm.value = ''
    await loadCustomer()
    tab.value = 'summary'
    showSuccess(t('customers.deleted'))
  } catch (err) {
    showError(err)
  }
}

onMounted(loadCustomer)
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="ob-row" style="margin-bottom: 10px">
          <router-link to="/customers" class="btn btn--ghost btn--sm" style="padding-left: 0">
            {{ t('common.back') }}
          </router-link>
          <span class="label">{{ t('customers.profile') }}</span>
        </div>
        <h1 class="display display--md">{{ customer ? customer.name : '...' }}</h1>
      </div>

      <div v-if="customer" class="ob-row">
        <span class="status" :class="{ 'status--on': customer.is_active }">
          {{ customer.is_active ? t('common.active') : t('common.inactive') }}
        </span>
        <button
          type="button"
          class="toggle"
          role="switch"
          :aria-checked="customer.is_active"
          :aria-label="t('customers.toggleActive', { name: customer.name })"
          @click="toggleActive"
        ></button>
      </div>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <div v-if="loading" class="card">
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <div v-else-if="customer" class="ob-stack" style="display: grid; gap: 20px">
    <div class="tabs" role="tablist">
      <button type="button" class="tab" role="tab" :aria-selected="tab === 'summary'" @click="tab = 'summary'">
        {{ t('customers.tabSummary') }}
      </button>
      <button type="button" class="tab" role="tab" :aria-selected="tab === 'edit'" @click="tab = 'edit'">
        {{ t('customers.tabEdit') }}
      </button>
      <button
        v-for="p in panels"
        :key="panelTabKey(p)"
        type="button"
        class="tab"
        role="tab"
        :aria-selected="tab === panelTabKey(p)"
        @click="tab = panelTabKey(p)"
      >{{ p.title }}</button>
      <button v-if="isOwner" type="button" class="tab" role="tab" :aria-selected="tab === 'privacy'" @click="tab = 'privacy'">
        {{ t('customers.tabPrivacy') }}
      </button>
    </div>

    <div class="bento">
      <section v-if="tab === 'summary'" class="card col-6">
        <div class="card__head"><span>{{ t('customers.spentCard') }}</span></div>
        <div class="num-xl">{{ formatCents(customer.total_spent_cents) }}</div>
        <p class="muted" style="margin: 12px 0 0">{{ t('customers.ordersRegistered', { count: customer.orders_count }) }}</p>
      </section>

      <section v-if="tab === 'summary'" class="card col-6">
        <div class="card__head"><span>{{ t('customers.accountCard') }}</span></div>
        <ul class="list">
          <li><span class="muted">{{ t('customers.colEmail') }}</span><span class="mono">{{ customer.email }}</span></li>
          <li><span class="muted">{{ t('customers.colDocument') }}</span><span class="mono">{{ customer.document || '—' }}</span></li>
          <li><span class="muted">{{ t('customers.colPhone') }}</span><span class="mono">{{ customer.phone || '—' }}</span></li>
          <li>
            <span class="muted">{{ t('customers.marketingOptIn') }}</span>
            <span>
              {{ customer.marketing_opt_in.opted_in ? t('customers.optInYes') : t('customers.optInNo') }}
              <span v-if="customer.marketing_opt_in.changed_at" class="muted">
                · {{ t(`customers.optInOrigin.${customer.marketing_opt_in.origin}`) }} · {{ formatDateTime(customer.marketing_opt_in.changed_at) }}
              </span>
            </span>
          </li>
          <li><span class="muted">{{ t('customers.colExternalId') }}</span><span class="mono">{{ customer.external_id || '—' }}</span></li>
          <li><span class="muted">ID</span><span class="mono" style="font-size: 12px">{{ customer.id }}</span></li>
          <li><span class="muted">{{ t('customers.colCreated') }}</span><span class="mono">{{ formatDateTime(customer.created_at) }}</span></li>
        </ul>
      </section>

      <section v-if="tab === 'edit'" class="card col-12">
        <div class="card__head"><span>{{ t('customers.editCard') }}</span></div>
        <form class="ob-grid-4" style="align-items: end" @submit.prevent="saveCustomer">
          <div class="field-wrap">
            <label class="label" for="cus-name">{{ t('customers.colName') }}</label>
            <input id="cus-name" v-model="form.name" required maxlength="150" class="field" />
          </div>
          <div class="field-wrap">
            <label class="label" for="cus-doc">{{ t('customers.colDocument') }}</label>
            <input id="cus-doc" v-model="form.document" maxlength="64" class="field mono" />
          </div>
          <div class="field-wrap">
            <label class="label" for="cus-phone">{{ t('customers.colPhone') }}</label>
            <input id="cus-phone" v-model="form.phone" maxlength="32" class="field mono" />
          </div>
          <div class="field-wrap">
            <label class="label" for="cus-ext">{{ t('customers.colExternalId') }}</label>
            <input id="cus-ext" v-model="form.external_id" maxlength="120" class="field mono" />
          </div>
          <div>
            <button type="submit" :disabled="saving" class="btn btn--primary">
              {{ saving ? t('ax.saving') : t('common.save') }}
            </button>
          </div>
        </form>
      </section>

      <section v-if="isOwner && tab === 'privacy'" class="card col-12">
        <div class="card__head"><span>{{ t('customers.privacyCard') }}</span></div>
        <p class="muted" style="margin: 0 0 14px; font-size: 14px">{{ t('customers.privacyHint') }}</p>
        <div class="ob-row" style="flex-wrap: wrap">
          <button type="button" class="btn btn--sm" @click="exportData">{{ t('customers.export') }}</button>
        </div>
        <div style="margin-top: 24px; padding-top: 20px; border-top: 1px solid var(--color-hairline)">
          <p class="muted" style="margin: 0 0 10px; font-size: 14px">
            {{ t('customers.deleteTypeEmail', { email: customer.email }) }}
          </p>
          <div class="ob-row" style="flex-wrap: wrap">
            <input
              v-model="deleteConfirm"
              class="field mono"
              style="max-width: 320px"
              autocomplete="off"
              :placeholder="customer.email"
              :aria-label="t('customers.deleteTypeEmail', { email: customer.email })"
            />
            <button
              type="button"
              class="btn btn--sm"
              :disabled="deleteConfirm.trim().toLowerCase() !== customer.email.toLowerCase()"
              @click="deletePersonalData"
            >{{ t('customers.delete') }}</button>
          </div>
        </div>
      </section>

      <PluginPanel v-if="activePanel()" :panel="activePanel()!" slot-name="customer.detail" />

      <section v-if="tab === 'summary'" class="card col-12">
        <div class="card__head">
          <span>{{ t('customers.historyCard') }}</span>
          <span>{{ customer.orders.length }} {{ t('common.records') }}</span>
        </div>

        <p v-if="customer.orders.length === 0" class="muted">{{ t('customers.noOrders') }}</p>

        <div v-else style="overflow-x: auto">
        <table class="table">
          <thead>
            <tr>
              <th>{{ t('dash.colOrder') }}</th>
              <th>{{ t('dash.colStatus') }}</th>
              <th>{{ t('orders.colDate') }}</th>
              <th>{{ t('dash.colItems') }}</th>
              <th class="num">{{ t('dash.colTotal') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="o in customer.orders" :key="o.id">
              <td class="mono">
                <router-link :to="`/orders/${o.id}`" style="color: var(--color-white); text-decoration: none">
                  {{ o.order_number }}
                </router-link>
              </td>
              <td>
                <span class="status" :class="{ 'status--on': o.status === 'paid' || o.status === 'delivered' }">
                  {{ statusLabel(o.status) }}
                </span>
              </td>
              <td class="mono muted" style="font-size: 12px">{{ formatDateTime(o.created_at) }}</td>
              <td class="muted">{{ o.items.length }}</td>
              <td class="num">{{ formatCents(o.total_cents) }}</td>
            </tr>
          </tbody>
        </table>
        </div>
      </section>
    </div>
    </div>
  </div>
</template>
