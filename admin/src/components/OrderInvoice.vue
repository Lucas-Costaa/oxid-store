<script setup lang="ts">
import { reactive, ref, watch } from 'vue'
import { apiRequest, type OrderInvoice } from '../lib/api'
import { t } from '../lib/i18n'

const props = defineProps<{ orderId: string; invoice?: OrderInvoice | null }>()
const emit = defineEmits<{ saved: []; error: [unknown] }>()

const STATUSES = ['pending', 'authorized', 'rejected', 'canceled'] as const
const form = reactive({ status: 'authorized', number: '', series: '', access_key: '', danfe_url: '', xml_url: '' })
const saving = ref(false)

watch(
  () => props.invoice,
  (invoice) => {
    form.status = invoice?.status ?? 'authorized'
    form.number = invoice?.number ?? ''
    form.series = invoice?.series ?? ''
    form.access_key = invoice?.access_key ?? ''
    form.danfe_url = invoice?.danfe_url ?? ''
    form.xml_url = invoice?.xml_url ?? ''
  },
  { immediate: true },
)

async function save() {
  saving.value = true
  try {
    await apiRequest(`/api/v1/admin/orders/${props.orderId}/invoice`, { method: 'PUT', body: JSON.stringify(form) })
    emit('saved')
  } catch (err) {
    emit('error', err)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <section class="card col-12" style="display: grid; gap: 14px">
    <div class="card__head" style="margin-bottom: 0">
      <span>{{ t('invoice.title') }}</span>
      <span v-if="invoice" class="tag">{{ t(`invoice.status.${invoice.status}`) }}</span>
    </div>

    <p v-if="!invoice" class="muted" style="margin: 0">{{ t('invoice.none') }}</p>
    <div v-else-if="invoice.danfe_url || invoice.xml_url" class="ob-row" style="gap: 10px">
      <a v-if="invoice.danfe_url" :href="invoice.danfe_url" class="btn btn--sm" target="_blank" rel="noopener noreferrer">DANFE (PDF)</a>
      <a v-if="invoice.xml_url" :href="invoice.xml_url" class="btn btn--sm" target="_blank" rel="noopener noreferrer">XML</a>
    </div>

    <details>
      <summary class="label" style="cursor: pointer">{{ t('invoice.edit') }}</summary>
      <form style="display: grid; gap: 12px; margin-top: 12px" @submit.prevent="save">
        <div class="ob-row" style="gap: 12px; flex-wrap: wrap">
          <div class="field-wrap">
            <label class="label" for="invoice-status">{{ t('invoice.statusLabel') }}</label>
            <select id="invoice-status" v-model="form.status" class="field">
              <option v-for="s in STATUSES" :key="s" :value="s">{{ t(`invoice.status.${s}`) }}</option>
            </select>
          </div>
          <div class="field-wrap">
            <label class="label" for="invoice-number">{{ t('invoice.number') }}</label>
            <input id="invoice-number" v-model="form.number" inputmode="numeric" maxlength="9" class="field mono" />
          </div>
          <div class="field-wrap">
            <label class="label" for="invoice-series">{{ t('invoice.series') }}</label>
            <input id="invoice-series" v-model="form.series" inputmode="numeric" maxlength="3" class="field mono" />
          </div>
        </div>
        <div class="field-wrap">
          <label class="label" for="invoice-key">{{ t('invoice.accessKey') }}</label>
          <input id="invoice-key" v-model="form.access_key" maxlength="60" class="field mono" />
        </div>
        <div class="field-wrap">
          <label class="label" for="invoice-danfe">{{ t('invoice.danfeUrl') }}</label>
          <input id="invoice-danfe" v-model="form.danfe_url" type="url" placeholder="https://" class="field mono" />
        </div>
        <div class="field-wrap">
          <label class="label" for="invoice-xml">{{ t('invoice.xmlUrl') }}</label>
          <input id="invoice-xml" v-model="form.xml_url" type="url" placeholder="https://" class="field mono" />
        </div>
        <div>
          <button type="submit" :disabled="saving" class="btn btn--sm">{{ saving ? t('ax.saving') : t('common.save') }}</button>
        </div>
      </form>
    </details>
  </section>
</template>
