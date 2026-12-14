<script setup lang="ts">
import { computed } from 'vue'
import type { PluginManifest } from '../lib/api'
import { t } from '../lib/i18n'

// The same keys the server uses to decide whether an update needs a new review.
const props = defineProps<{ manifest: PluginManifest; newGrants?: string[] }>()

const grants = computed(() => {
  const spec = props.manifest.integration
  if (!spec) return []
  return [
    ...spec.actions.map((a) => ({ key: `action:${a}`, label: t(`as.grant.${a}`) })),
    ...(spec.order_details ? [{ key: 'data:order_details', label: t('as.grant.order_details') }] : []),
    ...(spec.invoice_data ? [{ key: 'data:invoice', label: t('as.grant.invoice_data') }] : []),
    ...(spec.oauth_callback ? [{ key: 'inbound:oauth_callback', label: t('as.grant.oauth_callback') }] : []),
    ...(spec.webhooks ? [{ key: 'inbound:webhooks', label: t('as.grant.webhooks') }] : []),
    ...spec.events.map((e) => ({ key: `event:${e}`, label: t('as.grant.event', { event: e }) })),
  ]
})
</script>

<template>
  <div v-if="manifest.integration" class="ob-row" style="flex-wrap: wrap">
    <span class="label">{{ t('as.grants') }}</span>
    <span v-for="g in grants" :key="g.key" class="tag" :class="{ 'tag--primary': newGrants?.includes(g.key) }">
      {{ g.label }}<template v-if="newGrants?.includes(g.key)"> · {{ t('plugins.newPerm') }}</template>
    </span>
    <span v-if="manifest.integration.schedule_minutes" class="muted" style="font-size: 13px">
      {{ t('as.everyMinutes', { minutes: manifest.integration.schedule_minutes }) }}
    </span>
  </div>
</template>
