<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { apiRequest, type PluginDetail } from '../lib/api'
import { formatDateTime, t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import MarkdownView from '../components/MarkdownView.vue'
import IntegrationGrants from '../components/IntegrationGrants.vue'
import PluginAccess from '../components/PluginAccess.vue'
import PluginOutbound from '../components/PluginOutbound.vue'
import PluginJobs from '../components/PluginJobs.vue'
import PluginVersions from '../components/PluginVersions.vue'
import PluginTestPanel from '../components/PluginTestPanel.vue'
import { confirmDanger } from '../lib/confirm'

type Tab = 'overview' | 'config' | 'test' | 'versions' | 'agents'
const tabs: { id: Tab; label: string }[] = [
  { id: 'overview', label: 'plugins.tabOverview' },
  { id: 'config', label: 'plugins.tabConfig' },
  { id: 'test', label: 'plugins.tabTest' },
  { id: 'versions', label: 'plugins.tabVersions' },
  { id: 'agents', label: 'plugins.tabAgents' },
]

const route = useRoute()
const router = useRouter()
const plugin = ref<PluginDetail | null>(null)
const draft = ref<Record<string, unknown>>({})
const tab = ref<Tab>('overview')
const loading = ref(true)
const copied = ref(false)
const { error, feedback, showError, showSuccess, clear } = useFeedback()
const slug = computed(() => String(route.params.slug))

async function load() {
  try {
    const found = await apiRequest<PluginDetail>(`/api/v1/admin/plugins/${slug.value}`)
    const values: Record<string, unknown> = { ...(found.config || {}) }
    for (const field of found.manifest.config_schema) {
      if (values[field.key] === undefined) {
        values[field.key] = field.default ?? (field.type === 'boolean' ? false : '')
      }
    }
    draft.value = values
    plugin.value = found
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function togglePlugin() {
  if (!plugin.value) return
  const { name, is_active } = plugin.value
  clear()
  try {
    await apiRequest(`/api/v1/admin/plugins/${slug.value}/toggle`, {
      method: 'PATCH',
      body: JSON.stringify({ is_active: !is_active }),
    })
    showSuccess(t(is_active ? 'plugins.toggledOff' : 'plugins.toggledOn', { name }))
    await load()
  } catch (err) {
    showError(err)
  }
}

async function saveConfig() {
  clear()
  try {
    await apiRequest(`/api/v1/admin/plugins/${slug.value}/config`, {
      method: 'PUT',
      body: JSON.stringify(draft.value),
    })
    showSuccess(t('plugins.configSaved', { slug: slug.value }))
    await load()
  } catch (err) {
    showError(err)
  }
}

async function removePlugin() {
  if (!plugin.value || !await confirmDanger(t('plugins.confirmRemove', { name: plugin.value.name }))) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/plugins/${slug.value}`, { method: 'DELETE' })
    await router.push('/plugins')
  } catch (err) {
    showError(err)
  }
}

async function onVersionChanged(version: string) {
  clear()
  await load()
  showSuccess(t('plugins.restored', { version }))
}

async function copyAgents() {
  try {
    await navigator.clipboard.writeText(plugin.value?.manifest.agents_md || '')
    copied.value = true
    setTimeout(() => (copied.value = false), 1800)
  } catch (err) {
    showError(err)
  }
}

onMounted(load)
</script>

<template>
  <div class="ob-page enter">
    <router-link to="/plugins" class="label">{{ t('plugins.back') }}</router-link>

    <FeedbackBar :error="error" :feedback="feedback" />

    <div v-if="loading" class="card">
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <template v-else-if="plugin">
      <header class="ob-header">
        <div>
          <div class="label" style="margin-bottom: 8px">{{ plugin.plugin_type }} · {{ plugin.slug }} · v{{ plugin.version }}</div>
          <h1 class="display display--md">{{ plugin.name }}</h1>
        </div>
        <div class="ob-row">
          <span class="status" :class="{ 'status--on': plugin.is_active }">
            {{ plugin.is_active ? t('common.active') : t('common.inactive') }}
          </span>
          <button type="button" class="toggle" role="switch" :aria-checked="plugin.is_active" :aria-label="plugin.name" :disabled="!plugin.is_active && plugin.missing_config.length > 0" @click="togglePlugin"></button>
          <button type="button" class="btn btn--ghost btn--sm" @click="removePlugin">{{ t('common.remove') }}</button>
        </div>
      </header>

      <div v-if="plugin.missing_config.length > 0" class="card ob-row" style="justify-content: space-between; flex-wrap: wrap">
        <span>{{ t('plugins.missingConfig', { fields: plugin.missing_config.join(', ') }) }}</span>
        <button type="button" class="btn btn--sm" @click="tab = 'config'">{{ t('plugins.tabConfig') }}</button>
      </div>

      <div class="tabs" role="tablist">
        <button v-for="item in tabs" :key="item.id" type="button" role="tab" class="tab" :aria-selected="tab === item.id" @click="tab = item.id">
          {{ t(item.label) }}
        </button>
      </div>

      <section v-if="tab === 'overview'" class="card" style="display: grid; gap: 16px">
        <p style="margin: 0">{{ plugin.manifest.description || t('plugins.noDescription') }}</p>
        <div v-if="plugin.manifest.author" class="muted">{{ plugin.manifest.author }}</div>
        <div class="ob-row" style="flex-wrap: wrap">
          <span class="label">{{ t('plugins.category') }}</span>
          <span class="tag">{{ t(`plugins.cat.${plugin.manifest.category}`) }}</span>
          <span v-if="plugin.manifest.min_oxidstore_version" class="muted" style="font-size: 13px">OxidStore ≥ {{ plugin.manifest.min_oxidstore_version }}</span>
        </div>
        <div v-if="plugin.in_use" class="ob-row"><span class="tag tag--primary">{{ t('plugins.inUse') }}</span></div>
        <div class="ob-row" style="flex-wrap: wrap">
          <span class="label">{{ t('plugins.sandboxHttp') }}</span>
          <span v-if="plugin.manifest.permissions.length === 0" class="muted">{{ t('plugins.noPerms') }}</span>
          <span v-for="host in plugin.manifest.permissions" :key="host" class="tag tag--primary">{{ host }}</span>
        </div>
        <IntegrationGrants :manifest="plugin.manifest" />
        <PluginAccess :manifest="plugin.manifest" />
        <PluginOutbound :key="`${plugin.slug}-outbound`" :slug="plugin.slug" />
        <PluginJobs v-if="plugin.plugin_type === 'integration'" :key="plugin.slug" :slug="plugin.slug" />
        <div v-if="plugin.required_exports.length > 0" class="ob-row" style="flex-wrap: wrap">
          <span class="label">{{ t('plugins.exports') }}</span>
          <span v-for="name in plugin.required_exports" :key="name" class="tag">
            {{ plugin.missing_exports.includes(name) ? '✗' : '✓' }} {{ name }}
          </span>
        </div>
        <div class="mono muted" style="font-size: 12px; overflow-wrap: anywhere">
          plugin.wasm {{ (plugin.wasm_size / 1024).toFixed(0) }} KB · sha256 {{ plugin.sha256 }}
        </div>
        <div class="muted" style="font-size: 13px">
          {{ t('plugins.installedAt') }} {{ formatDateTime(plugin.created_at) }} · {{ t('plugins.updatedAt') }} {{ formatDateTime(plugin.updated_at) }}
        </div>
      </section>

      <section v-else-if="tab === 'config'" class="card">
        <p v-if="plugin.manifest.config_schema.length === 0" class="muted" style="margin: 0">{{ t('plugins.noConfig') }}</p>
        <form
          v-if="plugin.manifest.config_schema.length > 0"
          style="display: grid; gap: 18px"
          @submit.prevent="saveConfig"
        >
          <div class="label">{{ t('plugins.configSchema') }}</div>

          <div class="ob-grid-2">
            <div v-for="field in plugin.manifest.config_schema" :key="field.key" class="field-wrap">
              <label class="label" :for="`${plugin.slug}-${field.key}`">
                {{ field.label }}
                <span v-if="field.required" style="color: var(--color-primary)">*</span>
              </label>

              <div v-if="field.type === 'boolean'" class="ob-row" style="min-height: 44px">
                <button
                  type="button"
                  class="toggle"
                  role="switch"
                  :id="`${plugin.slug}-${field.key}`"
                  :aria-checked="Boolean(draft[field.key])"
                  :aria-label="field.label"
                  @click="draft[field.key] = !draft[field.key]"
                ></button>
                <span class="muted" style="font-size: 14px">{{ field.description || t('plugins.enabled') }}</span>
              </div>

              <select
                v-else-if="field.type === 'select'"
                :id="`${plugin.slug}-${field.key}`"
                v-model="draft[field.key]"
                class="field"
              >
                <option v-for="opt in field.options || []" :key="opt" :value="opt">{{ opt }}</option>
              </select>

              <input
                v-else
                :id="`${plugin.slug}-${field.key}`"
                v-model="draft[field.key]"
                :type="field.type === 'password' || field.type === 'secret' || field.secret ? 'password' : field.type === 'number' ? 'number' : 'text'"
                :required="field.required"
                :placeholder="field.description || field.key"
                class="field"
              />
            </div>
          </div>

          <div>
            <button type="submit" class="btn">{{ t('plugins.saveConfig') }}</button>
          </div>
        </form>
      </section>

      <PluginTestPanel v-else-if="tab === 'test'" :key="plugin.slug" :slug="plugin.slug" :type="plugin.plugin_type" />

      <PluginVersions v-else-if="tab === 'versions'" :key="plugin.slug" :slug="plugin.slug" @changed="onVersionChanged" />

      <section v-else class="card" style="display: grid; gap: 12px">
        <p v-if="!plugin.manifest.agents_md" class="muted" style="margin: 0">{{ t('plugins.noAgents') }}</p>
        <template v-else>
          <div class="ob-row" style="justify-content: space-between; flex-wrap: wrap">
            <span class="muted" style="font-size: 13px">{{ t('plugins.agentsWarn') }}</span>
            <button type="button" class="btn btn--sm" @click="copyAgents">{{ copied ? t('plugins.copied') : t('plugins.copy') }}</button>
          </div>
          <MarkdownView :source="plugin.manifest.agents_md" />
        </template>
      </section>
    </template>
  </div>
</template>
