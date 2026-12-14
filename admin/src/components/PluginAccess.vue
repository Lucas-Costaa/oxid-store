<script setup lang="ts">
import { computed } from 'vue'
import type { PluginManifest } from '../lib/api'
import { t } from '../lib/i18n'

// Grant keys match the ones the server compares to decide whether an update needs a new review.
const props = defineProps<{ manifest: PluginManifest; newGrants?: string[] }>()

const readsCustomerData = computed(
  () =>
    (props.manifest.capabilities?.read ?? []).some((r) => r === 'carts' || r === 'orders') ||
    !!props.manifest.integration?.order_details ||
    !!props.manifest.integration?.invoice_data,
)

const hosts = computed(() => props.manifest.permissions)

const rows = computed(() => {
  const caps = props.manifest.capabilities
  const list: { key: string; text: string }[] = []
  for (const resource of caps?.read ?? []) {
    list.push({ key: `capability:read:${resource}`, text: t(`access.read.${resource}`) })
  }
  if (props.manifest.integration?.order_details) {
    list.push({ key: 'data:order_details', text: t('as.grant.order_details') })
  }
  if (props.manifest.integration?.invoice_data) {
    list.push({ key: 'data:invoice', text: t('as.grant.invoice_data') })
  }
  if (props.manifest.integration?.oauth_callback) {
    list.push({ key: 'inbound:oauth_callback', text: t('as.grant.oauth_callback') })
  }
  if (caps?.storage) {
    list.push({ key: 'capability:storage', text: t('access.storage', { kb: caps.storage.max_kb }) })
  }
  for (const panel of caps?.admin_panels ?? []) {
    list.push({
      key: `admin_panel:${panel.slot}`,
      text: t('access.panel', { title: panel.title, where: t(`access.slot.${panel.slot}`) }),
    })
  }
  return list
})

const isNew = (key: string) => props.newGrants?.includes(key)
</script>

<template>
  <div v-if="rows.length > 0 || readsCustomerData" style="display: grid; gap: 10px">
    <div v-if="rows.length > 0" style="display: grid; gap: 6px">
      <span class="label">{{ t('access.title') }}</span>
      <ul class="list" style="margin: 0">
        <li v-for="row in rows" :key="row.key" style="gap: 10px">
          <span style="font-size: 14px">{{ row.text }}</span>
          <span v-if="isNew(row.key)" class="tag tag--primary">{{ t('plugins.newPerm') }}</span>
        </li>
      </ul>
    </div>

    <p
      v-if="readsCustomerData && hosts.length > 0"
      role="alert"
      style="margin: 0; padding: 10px 12px; border: 1px solid var(--color-primary); border-left-width: 3px; font-size: 14px"
    >
      <strong>{{ t('access.riskTitle') }}</strong>
      {{ t('access.risk', { hosts: hosts.join(', ') }) }}
      {{ t('access.hostsOnly') }}
    </p>
    <p
      v-else-if="readsCustomerData"
      class="muted"
      style="margin: 0; padding: 10px 12px; border: 1px solid var(--color-hairline-strong); border-left-width: 3px; font-size: 14px"
    >
      {{ t('access.safe') }}
    </p>
  </div>
</template>
