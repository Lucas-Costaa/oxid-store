<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { apiRequest, type CollectionModel, type MediaAsset } from '../lib/api'
import { t } from '../lib/i18n'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import { confirmDanger } from '../lib/confirm'

/** Levels the server accepts. */
const MAX_DEPTH = 3

type Row = CollectionModel & { depth: number; first: boolean; last: boolean }

const collections = ref<CollectionModel[]>([])
const loading = ref(true)
const busy = ref(false)
const { error, feedback, showError, showSuccess, clear } = useFeedback()

// `null`: the dialog is closed. An empty id: a new collection.
const form = ref<string | null>(null)
const draft = reactive({ name: '', description: '', parentId: '', imageUrl: '' })
const picking = ref(false)
const vFocus = { mounted: (el: HTMLElement) => el.focus() }

const byPosition = (a: CollectionModel, b: CollectionModel) =>
  a.position - b.position || a.name.localeCompare(b.name)

const childrenOf = (parent: string | null) =>
  collections.value.filter((c) => (c.parent_id ?? null) === parent).sort(byPosition)

/** The tree read top to bottom: each collection followed by what is under it. */
const rows = computed<Row[]>(() => {
  const walk = (parent: string | null, depth: number): Row[] =>
    childrenOf(parent).flatMap((c, i, list) => [
      { ...c, depth, first: i === 0, last: i === list.length - 1 },
      ...walk(c.id, depth + 1),
    ])
  return walk(null, 0)
})

/** Levels taken by a collection and what is under it. */
const height = (id: string): number => 1 + Math.max(0, ...childrenOf(id).map((c) => height(c.id)))

/** Where the collection being edited may go: not under itself, and within the depth limit. */
const parentOptions = computed(() => {
  const self = form.value || null
  const blocked = new Set<string>()
  for (const row of rows.value) {
    if (row.id === self || (row.parent_id && blocked.has(row.parent_id))) blocked.add(row.id)
  }
  const levels = self ? height(self) : 1
  return rows.value.filter((r) => !blocked.has(r.id) && r.depth + 1 + levels <= MAX_DEPTH)
})

async function loadCollections() {
  try {
    collections.value = await apiRequest<CollectionModel[]>('/api/v1/admin/collections')
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

function openForm(col: CollectionModel | null, parentId = '') {
  clear()
  form.value = col?.id ?? ''
  draft.name = col?.name ?? ''
  draft.description = col?.description ?? ''
  draft.parentId = col ? (col.parent_id ?? '') : parentId
  draft.imageUrl = col?.image_url ?? ''
}

function closeForm() {
  form.value = null
  picking.value = false
}

function pickImage(asset: MediaAsset) {
  draft.imageUrl = asset.url
  picking.value = false
}

async function save() {
  clear()
  busy.value = true
  const id = form.value
  const body = {
    name: draft.name,
    description: draft.description,
    parent_id: draft.parentId || null,
    image_url: draft.imageUrl,
  }
  try {
    if (id) {
      await apiRequest(`/api/v1/admin/collections/${id}`, { method: 'PUT', body: JSON.stringify(body) })
    } else {
      // A new one goes after its siblings.
      const position = Math.max(-1, ...childrenOf(body.parent_id).map((c) => c.position)) + 1
      await apiRequest('/api/v1/admin/collections', { method: 'POST', body: JSON.stringify({ ...body, position }) })
    }
    closeForm()
    showSuccess(t(id ? 'collections.saved' : 'collections.created'))
    await loadCollections()
  } catch (err) {
    showError(err)
  } finally {
    busy.value = false
  }
}

/** Move one row among its siblings: swap, then renumber them 0..n-1. */
async function move(col: CollectionModel, delta: -1 | 1) {
  const list = childrenOf(col.parent_id ?? null)
  const i = list.findIndex((c) => c.id === col.id)
  const j = i + delta
  if (i < 0 || j < 0 || j >= list.length) return
  ;[list[i], list[j]] = [list[j], list[i]]
  clear()
  busy.value = true
  try {
    for (const [index, c] of list.entries()) {
      if (c.position !== index) {
        await apiRequest(`/api/v1/admin/collections/${c.id}`, {
          method: 'PUT',
          body: JSON.stringify({ position: index }),
        })
      }
    }
    showSuccess(t('collections.reordered'))
  } catch (err) {
    showError(err)
  } finally {
    busy.value = false
    await loadCollections()
  }
}

async function removeCollection(col: CollectionModel) {
  if (!await confirmDanger(t('collections.confirmDelete', { name: col.name }))) return
  clear()
  try {
    await apiRequest(`/api/v1/admin/collections/${col.id}`, { method: 'DELETE' })
    showSuccess(t('collections.deleted'))
    await loadCollections()
  } catch (err) {
    showError(err)
  }
}

// With the image picker open, Escape closes only the picker.
function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && !picking.value) closeForm()
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  loadCollections()
})
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="label" style="margin-bottom: 8px">{{ t('collections.eyebrow') }}</div>
        <h1 class="display display--md">{{ t('nav.collections') }}</h1>
      </div>
      <button type="button" class="btn btn--primary" @click="openForm(null)">{{ t('collections.createBtn') }}</button>
    </header>

    <FeedbackBar :error="form === null ? error : ''" :feedback="feedback" />

    <div v-if="loading" class="card">
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <section v-else class="card">
      <div class="card__head">
        <span>{{ t('collections.listCard') }}</span>
        <span class="label mono">{{ collections.length }} {{ t('common.items') }}</span>
      </div>
      <p v-if="rows.length === 0" class="muted">{{ t('collections.empty') }}</p>
      <ul v-else class="tree">
        <li v-for="col in rows" :key="col.id" class="tree__row" :style="{ '--depth': col.depth }">
          <span v-if="col.depth" class="tree__branch" aria-hidden="true"></span>
          <img v-if="col.image_url" :src="col.image_url" alt="" class="tree__thumb" />
          <span v-else class="tree__thumb tree__thumb--empty" aria-hidden="true">{{ col.name.charAt(0) }}</span>
          <button type="button" class="tree__name" @click="openForm(col)">
            <strong>{{ col.name }}</strong>
            <span class="muted">/c/{{ col.slug }}<template v-if="col.description"> · {{ col.description }}</template></span>
          </button>
          <div class="tree__actions">
            <button
              v-if="col.depth < MAX_DEPTH - 1"
              type="button"
              class="btn btn--ghost btn--sm"
              @click="openForm(null, col.id)"
            >+ {{ t('collections.addSub') }}</button>
            <button type="button" class="btn btn--ghost btn--sm" :disabled="busy || col.first" :aria-label="`${t('collections.moveUp')}: ${col.name}`" @click="move(col, -1)">▲</button>
            <button type="button" class="btn btn--ghost btn--sm" :disabled="busy || col.last" :aria-label="`${t('collections.moveDown')}: ${col.name}`" @click="move(col, 1)">▼</button>
            <button type="button" class="btn btn--sm" @click="openForm(col)">{{ t('collections.edit') }}</button>
            <button type="button" class="btn btn--ghost btn--sm" @click="removeCollection(col)">{{ t('common.delete') }}</button>
          </div>
        </li>
      </ul>
    </section>

    <Teleport to="body">
      <div
        v-if="form !== null"
        class="overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="col-form-title"
        style="position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding: 20px"
        @click.self="closeForm"
      >
        <form class="card enter col-dialog" @submit.prevent="save">
          <div class="card__head" style="margin-bottom: 0">
            <span id="col-form-title">{{ form ? t('collections.editCard') : t('collections.newCard') }}</span>
          </div>
          <FeedbackBar :error="error" />
          <div class="field-wrap">
            <label class="label" for="col-name">{{ t('collections.fieldName') }}</label>
            <input id="col-name" v-model="draft.name" v-focus required :placeholder="t('collections.placeholderName')" class="field" />
          </div>
          <div class="field-wrap">
            <label class="label" for="col-parent">{{ t('collections.fieldParent') }}</label>
            <select id="col-parent" v-model="draft.parentId" class="field">
              <option value="">{{ t('collections.topLevel') }}</option>
              <option v-for="c in parentOptions" :key="c.id" :value="c.id">{{ '\u00a0\u00a0\u00a0'.repeat(c.depth) }}{{ c.name }}</option>
            </select>
          </div>
          <div class="field-wrap">
            <label class="label" for="col-desc">{{ t('collections.fieldDesc') }}</label>
            <textarea id="col-desc" v-model="draft.description" rows="3" :placeholder="t('collections.optional')" class="field field--area"></textarea>
          </div>
          <div class="field-wrap">
            <span class="label">{{ t('collections.fieldImage') }}</span>
            <div class="ob-row">
              <img v-if="draft.imageUrl" :src="draft.imageUrl" alt="" class="col-preview" />
              <button type="button" class="btn btn--sm" @click="picking = true">{{ t('collections.chooseImage') }}</button>
              <button v-if="draft.imageUrl" type="button" class="btn btn--ghost btn--sm" @click="draft.imageUrl = ''">{{ t('collections.removeImage') }}</button>
            </div>
          </div>
          <div class="ob-row" style="justify-content: flex-end">
            <button type="button" class="btn btn--ghost" @click="closeForm">{{ t('common.cancel') }}</button>
            <button type="submit" class="btn btn--primary" :disabled="busy || !draft.name.trim()">{{ t('common.save') }}</button>
          </div>
        </form>
      </div>
    </Teleport>
    <MediaPickerModal v-if="picking" @select="pickImage" @close="picking = false" />
  </div>
</template>

<style scoped>
.tree { list-style: none; margin: 0; padding: 0; }
.tree__row {
  display: flex; align-items: center; gap: 14px; flex-wrap: wrap;
  padding: 12px 0 12px calc(var(--depth) * 36px);
  border-top: 1px solid var(--color-hairline);
}
.tree__row:first-child { border-top: 0; }
.tree__branch {
  width: 14px; height: 18px; margin: -18px -4px 0 -18px;
  border-left: 1px solid var(--color-hairline-strong); border-bottom: 1px solid var(--color-hairline-strong);
}
.tree__thumb { width: 40px; height: 40px; object-fit: cover; border-radius: var(--radius-control); flex: none; }
.tree__thumb--empty { display: grid; place-items: center; background: var(--color-surface2); color: var(--color-text-muted); text-transform: uppercase; }
.tree__name {
  flex: 1 1 200px; min-width: 0; display: grid; gap: 2px; text-align: left;
  background: none; border: 0; padding: 0; color: var(--color-white); font: inherit; cursor: pointer;
}
.tree__name span { font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tree__actions { display: flex; gap: 6px; flex-wrap: wrap; margin-left: auto; }
.col-dialog { width: 100%; max-width: 520px; max-height: 90vh; overflow-y: auto; display: grid; gap: 16px; justify-self: center; border-color: var(--color-hairline-strong); }
.col-preview { width: 72px; height: 72px; object-fit: cover; border-radius: var(--radius-control); }
</style>
