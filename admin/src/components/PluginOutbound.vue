<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { apiRequest, type PluginOutboundReport } from '../lib/api'
import { formatDateTime, t } from '../lib/i18n'

const props = defineProps<{ slug: string }>()
const report = ref<PluginOutboundReport | null>(null)

onMounted(async () => {
  report.value = await apiRequest<PluginOutboundReport>(`/api/v1/admin/plugins/${props.slug}/outbound`).catch(() => null)
})

const size = (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`)
</script>

<template>
  <div v-if="report && report.destinations.length" style="display: grid; gap: 8px">
    <span class="label">{{ t('outbound.title') }}</span>
    <ul class="list">
      <li v-for="row in report.destinations" :key="row.host" style="flex-wrap: wrap; gap: 10px">
        <span>
          <span class="mono" style="overflow-wrap: anywhere">{{ row.host }}</span>
          <span class="muted"> · {{ t('outbound.line', { requests: row.requests, sent: size(row.request_bytes), received: size(row.response_bytes) }) }}</span>
        </span>
        <span class="ob-row">
          <span v-if="row.blocked" class="tag tag--primary">{{ t('outbound.blocked', { n: row.blocked }) }}</span>
          <span v-if="row.failed" class="tag">{{ t('outbound.failed', { n: row.failed }) }}</span>
          <span class="mono muted" style="font-size: 12px">{{ formatDateTime(row.last_at) }}</span>
        </span>
      </li>
    </ul>
    <span class="muted" style="font-size: 13px">{{ t('outbound.note', { days: report.retention_days }) }}</span>
  </div>
</template>
