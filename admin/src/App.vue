<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import NavIcon, { type NavIconName } from './components/NavIcon.vue'
import { clearToken, isOwner, loadCurrentUser } from './lib/api'
import { AVAILABLE_LOCALES, currentLocale, setLocale, t } from './lib/i18n'
import { awaitingCount, refreshAwaitingCount } from './composables/useInbox'
import { pendingReviews, refreshPendingReviews } from './composables/useReviewsInbox'
import ConfirmHost from './components/ConfirmHost.vue'
import AlertBell from './components/AlertBell.vue'
import { refreshAlerts } from './composables/useAlerts'

const RAIL_COLLAPSED_KEY = 'oxidstore_rail_collapsed'
const GROUPS_COLLAPSED_KEY = 'oxidstore_groups_collapsed'

const route = useRoute()
const router = useRouter()

const isPublic = computed(() => Boolean(route.meta.public))
const storeUrl = import.meta.env.VITE_STOREFRONT_URL || '/'

const railCollapsed = ref(localStorage.getItem(RAIL_COLLAPSED_KEY) === '1')

function loadCollapsedGroups(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(GROUPS_COLLAPSED_KEY) || '{}')
  } catch {
    return {}
  }
}

const collapsedGroups = reactive<Record<string, boolean>>(loadCollapsedGroups())

let inboxTimer: ReturnType<typeof setInterval>
function pollInbox() {
  if (isPublic.value || document.hidden) return
  refreshAwaitingCount()
  refreshPendingReviews()
  refreshAlerts()
}
watch(() => route.path, pollInbox)
watch(() => route.path, () => isPublic.value || loadCurrentUser())
// Opening the panel on `/` doesn't change `route.path`, so the watcher above never fires then.
router.isReady().then(() => {
  if (!isPublic.value) loadCurrentUser()
})
onMounted(() => {
  inboxTimer = setInterval(pollInbox, 30000)
})
onBeforeUnmount(() => clearInterval(inboxTimer))

function toggleRail() {
  railCollapsed.value = !railCollapsed.value
  localStorage.setItem(RAIL_COLLAPSED_KEY, railCollapsed.value ? '1' : '0')
}

function toggleGroup(key: string) {
  collapsedGroups[key] = !collapsedGroups[key]
  localStorage.setItem(GROUPS_COLLAPSED_KEY, JSON.stringify(collapsedGroups))
}

const navGroups = computed(() => [
  {
    key: 'overview',
    title: t('nav.group.overview'),
    items: [{ to: '/', icon: 'dashboard' as NavIconName, label: t('nav.dashboard') }],
  },
  {
    key: 'catalog',
    title: t('nav.group.catalog'),
    items: [
      { to: '/products', icon: 'products' as NavIconName, label: t('nav.products') },
      { to: '/collections', icon: 'collections' as NavIconName, label: t('nav.collections') },
      { to: '/manufacturers', icon: 'manufacturers' as NavIconName, label: t('nav.manufacturers') },
      { to: '/media', icon: 'media' as NavIconName, label: t('nav.media') },
      { to: '/imports', icon: 'imports' as NavIconName, label: t('nav.imports') },
    ],
  },
  {
    key: 'sales',
    title: t('nav.group.sales'),
    items: [
      { to: '/orders', icon: 'orders' as NavIconName, label: t('nav.orders') },
      { to: '/returns', icon: 'returns' as NavIconName, label: t('nav.returns') },
      { to: '/messages', icon: 'messages' as NavIconName, label: t('nav.messages'), badge: awaitingCount.value },
      { to: '/reviews', icon: 'reviews' as NavIconName, label: t('nav.reviews'), badge: pendingReviews.value },
      { to: '/customers', icon: 'customers' as NavIconName, label: t('nav.customers') },
      { to: '/discounts', icon: 'discounts' as NavIconName, label: t('nav.discounts') },
      { to: '/subscriptions', icon: 'orders' as NavIconName, label: t('nav.subscriptions') },
      { to: '/email-templates', icon: 'messages' as NavIconName, label: t('nav.emails') },
    ],
  },
  {
    key: 'integrations',
    title: t('nav.group.integrations'),
    items: [
      { to: '/plugins', icon: 'plugins' as NavIconName, label: t('nav.plugins') },
      { to: '/webhooks', icon: 'webhooks' as NavIconName, label: t('nav.webhooks') },
      { to: '/chat', icon: 'ai' as NavIconName, label: t('nav.aiChat') },
      { to: '/ai', icon: 'ai' as NavIconName, label: t('nav.ai') },
      { to: '/social-login', icon: 'customers' as NavIconName, label: t('nav.social') },
    ],
  },
  {
    key: 'system',
    title: t('nav.group.system'),
    items: [
      { to: '/storefront', icon: 'storefront' as NavIconName, label: t('nav.storefront') },
      { to: '/audit-logs', icon: 'audit' as NavIconName, label: t('nav.auditLogs') },
      { to: '/security', icon: 'security' as NavIconName, label: t('nav.security') },
      { to: '/team', icon: 'customers' as NavIconName, label: t('nav.team') },
      { to: '/privacy', icon: 'privacy' as NavIconName, label: t('nav.privacy') },
      { to: '/settings', icon: 'settings' as NavIconName, label: t('nav.settings') },
    ],
  },
])

// Menu search: filters by label, ignoring case and accents.
const query = ref('')
const highlighted = ref(0)
const searchInput = ref<HTMLInputElement | null>(null)
const shortcutLabel = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘K' : 'Ctrl K'

function normalize(value: string): string {
  return value.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase().trim()
}

const allowedGroups = computed(() =>
  navGroups.value
    .map((group) => ({ ...group, items: group.items.filter((item) => isOwner.value || !router.resolve(item.to).meta.owner) }))
    .filter((group) => group.items.length > 0),
)

const visibleGroups = computed(() => {
  const term = normalize(query.value)
  if (!term) return allowedGroups.value
  return allowedGroups.value
    .map((group) => ({ ...group, items: group.items.filter((item) => normalize(item.label).includes(term)) }))
    .filter((group) => group.items.length > 0)
})

const matches = computed(() => (query.value.trim() ? visibleGroups.value.flatMap((group) => group.items) : []))
watch(query, () => (highlighted.value = 0))

function moveHighlight(step: number) {
  const total = matches.value.length
  if (total) highlighted.value = (highlighted.value + step + total) % total
}

function openHighlighted() {
  const item = matches.value[highlighted.value]
  if (!item) return
  router.push(item.to)
  clearSearch()
}

function clearSearch() {
  query.value = ''
  searchInput.value?.blur()
}

async function focusSearch() {
  if (railCollapsed.value) toggleRail()
  await nextTick()
  searchInput.value?.focus()
}

function onShortcut(event: KeyboardEvent) {
  if (isPublic.value || !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 'k') return
  event.preventDefault()
  focusSearch()
}
onMounted(() => window.addEventListener('keydown', onShortcut))
onBeforeUnmount(() => window.removeEventListener('keydown', onShortcut))

function isActive(to: string): boolean {
  if (to === '/') return route.path === '/'
  return route.path === to || route.path.startsWith(`${to}/`)
}

function logout() {
  clearToken()
  router.push('/login')
}
</script>

<template>
  <div v-if="isPublic">
    <router-view />
  </div>

  <div v-else class="ob-shell" :class="{ 'ob-shell--collapsed': railCollapsed }">
    <aside class="ob-rail">
      <div class="ob-rail__top">
        <div class="ob-brand">
          <div class="ob-row ob-brand__row">
            <div class="ob-brand__title dot-end">
              {{ railCollapsed ? 'OX' : 'OxidStore' }}
            </div>
            <button
              type="button"
              class="ob-collapse-btn"
              :title="railCollapsed ? t('nav.expand') : t('nav.collapse')"
              :aria-label="railCollapsed ? t('nav.expand') : t('nav.collapse')"
              :aria-expanded="!railCollapsed"
              @click="toggleRail"
            >
              <span aria-hidden="true">{{ railCollapsed ? '»' : '«' }}</span>
            </button>
          </div>
          <a
            v-if="!railCollapsed"
            :href="storeUrl"
            target="_blank"
            rel="noopener noreferrer"
            class="ob-store-link"
          >
            {{ t('nav.viewStore') }}
          </a>
        </div>

        <button
          v-if="railCollapsed"
          type="button"
          class="nav-search-btn"
          :title="t('nav.search')"
          :aria-label="t('nav.search')"
          @click="focusSearch"
        >
          <NavIcon name="search" />
        </button>
        <div v-else class="nav-search" role="search">
          <NavIcon name="search" />
          <input
            ref="searchInput"
            v-model="query"
            type="search"
            class="nav-search__input"
            :placeholder="t('nav.search')"
            :aria-label="t('nav.search')"
            autocomplete="off"
            @keydown.down.prevent="moveHighlight(1)"
            @keydown.up.prevent="moveHighlight(-1)"
            @keydown.enter.prevent="openHighlighted"
            @keydown.esc.prevent="clearSearch"
          />
          <kbd v-if="!query" class="nav-search__key">{{ shortcutLabel }}</kbd>
        </div>

        <nav class="ob-nav" :aria-label="t('nav.aria')">
          <div v-for="group in visibleGroups" :key="group.key" class="ob-nav__group">
            <button
              v-if="!railCollapsed"
              type="button"
              class="ob-nav__group-title"
              :aria-expanded="!collapsedGroups[group.key]"
              @click="toggleGroup(group.key)"
            >
              <span>{{ group.title }}</span>
              <span aria-hidden="true">{{ collapsedGroups[group.key] ? '[+]' : '[-]' }}</span>
            </button>

            <template v-if="railCollapsed || query.trim() || !collapsedGroups[group.key]">
              <router-link
                v-for="item in group.items"
                :key="item.to"
                :to="item.to"
                :title="item.label"
                :aria-label="railCollapsed ? item.label : undefined"
                class="ob-nav__item"
                :class="{ 'ob-nav__item--active': isActive(item.to), 'ob-nav__item--match': matches[highlighted]?.to === item.to }"
                :style="railCollapsed ? 'justify-content: center; padding: 0' : ''"
              >
                <NavIcon :name="item.icon" />
                <span v-if="!railCollapsed">{{ item.label }}</span>
                <span v-if="'badge' in item && item.badge" class="nav-badge" :class="{ 'nav-badge--rail': railCollapsed }">
                  {{ item.badge }}
                </span>
              </router-link>
            </template>
          </div>
          <p v-if="!visibleGroups.length" class="nav-empty" role="status">{{ t('nav.searchEmpty') }}</p>
        </nav>
      </div>

      <button
        v-if="railCollapsed"
        type="button"
        class="nav-search-btn nav-logout-btn"
        :title="t('nav.logout')"
        :aria-label="t('nav.logout')"
        @click="logout"
      >
        <NavIcon name="logout" />
      </button>
      <div v-else class="ob-rail__foot">
        <div class="ob-row" style="gap: 6px" role="group" :aria-label="t('nav.language')">
          <button
            v-for="loc in AVAILABLE_LOCALES"
            :key="loc.code"
            type="button"
            class="tag"
            :class="{ 'tag--primary': currentLocale === loc.code }"
            style="cursor: pointer; background: transparent"
            :aria-pressed="currentLocale === loc.code"
            :aria-label="loc.label"
            :lang="loc.code"
            @click="setLocale(loc.code)"
          >
            {{ loc.short }}
          </button>
        </div>

        <div class="ob-row" style="justify-content: space-between; align-items: flex-end">
          <span class="status status--on">LIVE</span>
          <span class="tategaki" lang="ja" aria-hidden="true">運用</span>
        </div>

        <button type="button" class="btn btn--ghost" style="width: 100%; justify-content: flex-start" @click="logout">
          <NavIcon name="logout" />
          {{ t('nav.logout') }}
        </button>
      </div>
    </aside>

    <AlertBell />

    <main class="ob-main">
      <router-view />
    </main>
  </div>

  <ConfirmHost />
</template>

<style scoped>
.nav-search { display: flex; align-items: center; gap: 8px; margin-top: 12px; padding: 0 10px; height: 36px; flex-shrink: 0; background: var(--color-surface2); border: 1px solid var(--color-hairline); border-radius: var(--radius-control); color: var(--color-text-muted); }
.nav-search:focus-within { border-color: var(--color-primary); }
.nav-search__input { flex: 1; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--color-white); font: 400 14px var(--font-body); }
.nav-search__input::placeholder { color: var(--color-text-muted); }
.nav-search__key { font: 10px var(--font-mono); padding: 2px 5px; border: 1px solid var(--color-hairline-strong); border-radius: 4px; white-space: nowrap; }
.nav-search-btn { display: grid; place-items: center; height: 36px; margin-top: 12px; flex-shrink: 0; background: transparent; border: 1px solid var(--color-hairline-strong); border-radius: var(--radius-control); color: var(--color-text-muted); cursor: pointer; }
.nav-search-btn:hover { color: var(--color-white); border-color: var(--color-white); }
.nav-empty { padding: 0 12px; font-size: 13px; color: var(--color-text-muted); }
.ob-brand__row { justify-content: space-between; flex-wrap: nowrap; }
.ob-shell--collapsed .ob-brand__row { flex-direction: column; gap: 8px; }
.nav-logout-btn { margin-top: 8px; }
@media (max-width: 640px) { .nav-search, .nav-search-btn { display: none; } }
.nav-badge { margin-left: auto; min-width: 20px; padding: 0 6px; border-radius: 10px; background: var(--color-primary); color: var(--color-on-primary); font: 11px/20px var(--font-mono); text-align: center; }
.nav-badge--rail { margin-left: 4px; }
</style>
