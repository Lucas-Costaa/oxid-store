<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { apiRequest, type CollectionModel } from '../lib/api'
import { t } from '../lib/i18n'
import type { SortOrder } from '../lib/orderStatus'
import { useFeedback } from '../composables/useFeedback'
import FeedbackBar from '../components/FeedbackBar.vue'
import SortTh from '../components/SortTh.vue'
import { confirmDanger } from '../lib/confirm'

const collections = ref<CollectionModel[]>([])
const loading = ref(true)
const { error, feedback, showError, showSuccess, clear } = useFeedback()
const sort = ref('position')
const order = ref<SortOrder>('asc')
const editingId = ref<string | null>(null)
const busy = ref(false)

const form = reactive({ name: '', description: '', position: 0, parentId: '', imageUrl: '' })
const edit = reactive({ name: '', description: '', position: 0, parentId: '', imageUrl: '' })

const byPosition = (a: CollectionModel, b: CollectionModel) =>
  a.position - b.position || a.name.localeCompare(b.name)

type Row = CollectionModel & { depth: number }

/** The tree read top to bottom: each collection followed by what is under it. */
const rows = computed<Row[]>(() => {
  const dir = order.value === 'asc' ? 1 : -1
  const compare = (a: CollectionModel, b: CollectionModel) =>
    dir * (sort.value === 'name' ? a.name.localeCompare(b.name) : byPosition(a, b))
  const walk = (parent: string | null, depth: number): Row[] =>
    collections.value
      .filter((c) => (c.parent_id ?? null) === parent)
      .sort(compare)
      .flatMap((c) => [{ ...c, depth }, ...walk(c.id, depth + 1)])
  return walk(null, 0)
})

const siblings = (col: CollectionModel) =>
  collections.value.filter((c) => (c.parent_id ?? null) === (col.parent_id ?? null)).sort(byPosition)

const isLast = (col: CollectionModel) => siblings(col).at(-1)?.id === col.id
const isFirst = (col: CollectionModel) => siblings(col)[0]?.id === col.id

/** Where a collection may go: anywhere but under itself. The server checks the depth. */
function parentOptions(self: string | null): Row[] {
  const blocked = new Set<string>()
  for (const row of rows.value) {
    if (row.id === self || (row.parent_id && blocked.has(row.parent_id))) blocked.add(row.id)
  }
  return rows.value.filter((r) => !blocked.has(r.id) && r.depth < 2)
}

const indent = (depth: number) => '— '.repeat(depth)

const canReorder = computed(() => sort.value === 'position' && order.value === 'asc' && !editingId.value && !busy.value)

function toggleSort(column: string) {
  if (sort.value === column) order.value = order.value === 'asc' ? 'desc' : 'asc'
  else {
    sort.value = column
    order.value = 'asc'
  }
}

async function loadCollections() {
  loading.value = true
  try {
    collections.value = await apiRequest<CollectionModel[]>('/api/v1/admin/collections')
  } catch (err) {
    showError(err)
  } finally {
    loading.value = false
  }
}

async function createCollection() {
  clear()
  try {
    await apiRequest('/api/v1/admin/collections', {
      method: 'POST',
      body: JSON.stringify({
        name: form.name,
        description: form.description || null,
        position: Number(form.position),
        parent_id: form.parentId || null,
        image_url: form.imageUrl || null,
      }),
    })
    form.name = ''
    form.description = ''
    form.parentId = ''
    form.imageUrl = ''
    showSuccess(t('collections.created'))
    await loadCollections()
  } catch (err) {
    showError(err)
  }
}

function startEdit(col: CollectionModel) {
  editingId.value = col.id
  edit.name = col.name
  edit.description = col.description ?? ''
  edit.position = col.position
  edit.parentId = col.parent_id ?? ''
  edit.imageUrl = col.image_url ?? ''
}

function cancelEdit() {
  editingId.value = null
}

async function saveEdit(col: CollectionModel) {
  clear()
  busy.value = true
  try {
    await apiRequest(`/api/v1/admin/collections/${col.id}`, {
      method: 'PUT',
      body: JSON.stringify({
        name: edit.name,
        description: edit.description,
        position: Number(edit.position) || 0,
        parent_id: edit.parentId || null,
        image_url: edit.imageUrl,
      }),
    })
    editingId.value = null
    showSuccess(t('collections.saved'))
    await loadCollections()
  } catch (err) {
    showError(err)
  } finally {
    busy.value = false
  }
}

/** Move one row among its siblings: swap, then renumber them 0..n-1. */
async function move(col: CollectionModel, delta: -1 | 1) {
  const list = siblings(col)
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

onMounted(loadCollections)
</script>

<template>
  <div class="ob-page enter">
    <header class="ob-header">
      <div>
        <div class="label" style="margin-bottom: 8px">{{ t('collections.eyebrow') }}</div>
        <h1 class="display display--md">{{ t('nav.collections') }}</h1>
      </div>
      <span class="label mono">{{ collections.length }} {{ t('common.items') }}</span>
    </header>

    <FeedbackBar :error="error" :feedback="feedback" />

    <section class="card">
      <div class="card__head"><span>{{ t('collections.newCard') }}</span></div>
      <form class="col-form" @submit.prevent="createCollection">
        <div class="field-wrap">
          <label class="label" for="col-new-name">{{ t('collections.fieldName') }}</label>
          <input id="col-new-name" v-model="form.name" required :placeholder="t('collections.placeholderName')" class="field" />
        </div>
        <div class="field-wrap">
          <label class="label" for="col-new-desc">{{ t('collections.fieldDesc') }}</label>
          <input id="col-new-desc" v-model="form.description" :placeholder="t('collections.optional')" class="field" />
        </div>
        <div class="field-wrap">
          <label class="label" for="col-new-pos">{{ t('collections.fieldPosition') }}</label>
          <input id="col-new-pos" v-model.number="form.position" type="number" class="field mono" />
        </div>
        <div class="field-wrap">
          <label class="label" for="col-new-parent">{{ t('collections.fieldParent') }}</label>
          <select id="col-new-parent" v-model="form.parentId" class="field">
            <option value="">{{ t('collections.topLevel') }}</option>
            <option v-for="c in parentOptions(null)" :key="c.id" :value="c.id">{{ indent(c.depth) }}{{ c.name }}</option>
          </select>
        </div>
        <div class="field-wrap">
          <label class="label" for="col-new-image">{{ t('collections.fieldImage') }}</label>
          <input id="col-new-image" v-model="form.imageUrl" :placeholder="t('collections.optional')" class="field" />
        </div>
        <button type="submit" class="btn btn--primary">{{ t('collections.createBtn') }}</button>
      </form>
    </section>

    <div v-if="loading" class="card">
      <div class="loader"><i></i><i></i><i></i><i></i><i></i><i></i></div>
    </div>

    <section v-else class="card">
      <div class="card__head"><span>{{ t('collections.listCard') }}</span></div>
      <p v-if="collections.length === 0" class="muted">{{ t('collections.empty') }}</p>
      <div v-else class="col-scroll">
        <table class="table">
          <thead>
            <tr>
              <SortTh :label="t('collections.fieldPosition')" column="position" :sort="sort" :order="order" @sort="toggleSort" />
              <SortTh :label="t('collections.fieldName')" column="name" :sort="sort" :order="order" @sort="toggleSort" />
              <th>{{ t('collections.colSlug') }}</th>
              <th>{{ t('collections.fieldDesc') }}</th>
              <th class="num">{{ t('collections.colActions') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="col in rows" :key="col.id">
              <template v-if="editingId === col.id">
                <td>
                  <input v-model.number="edit.position" type="number" class="field mono col-pos" :aria-label="t('collections.fieldPosition')" />
                </td>
                <td>
                  <input v-model="edit.name" required class="field" :aria-label="t('collections.fieldName')" />
                </td>
                <td>
                  <select v-model="edit.parentId" class="field" :aria-label="t('collections.fieldParent')">
                    <option value="">{{ t('collections.topLevel') }}</option>
                    <option v-for="c in parentOptions(col.id)" :key="c.id" :value="c.id">{{ indent(c.depth) }}{{ c.name }}</option>
                  </select>
                </td>
                <td>
                  <input v-model="edit.description" class="field" :aria-label="t('collections.fieldDesc')" />
                  <input v-model="edit.imageUrl" class="field" :placeholder="t('collections.fieldImage')" :aria-label="t('collections.fieldImage')" />
                </td>
                <td class="num">
                  <div class="col-actions">
                    <button type="button" class="btn btn--primary btn--sm" :disabled="busy || !edit.name.trim()" @click="saveEdit(col)">
                      {{ t('common.save') }}
                    </button>
                    <button type="button" class="btn btn--ghost btn--sm" @click="cancelEdit">{{ t('common.cancel') }}</button>
                  </div>
                </td>
              </template>
              <template v-else>
                <td class="mono muted">{{ col.position }}</td>
                <td :style="{ paddingLeft: `${12 + col.depth * 24}px` }">
                  <img v-if="col.image_url" :src="col.image_url" alt="" class="col-thumb" />
                  {{ col.name }}
                </td>
                <td class="mono muted">{{ col.slug }}</td>
                <td class="muted">{{ col.description || '—' }}</td>
                <td class="num">
                  <div class="col-actions">
                    <button
                      type="button"
                      class="btn btn--ghost btn--sm"
                      :disabled="!canReorder || isFirst(col)"
                      :title="canReorder ? t('collections.moveUp') : t('collections.reorderHint')"
                      :aria-label="`${t('collections.moveUp')}: ${col.name}`"
                      @click="move(col, -1)"
                    >▲</button>
                    <button
                      type="button"
                      class="btn btn--ghost btn--sm"
                      :disabled="!canReorder || isLast(col)"
                      :title="canReorder ? t('collections.moveDown') : t('collections.reorderHint')"
                      :aria-label="`${t('collections.moveDown')}: ${col.name}`"
                      @click="move(col, 1)"
                    >▼</button>
                    <button type="button" class="btn btn--sm" @click="startEdit(col)">{{ t('collections.edit') }}</button>
                    <button type="button" class="btn btn--ghost btn--sm" @click="removeCollection(col)">
                      {{ t('common.delete') }}
                    </button>
                  </div>
                </td>
              </template>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>

<style scoped>
.col-form { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; align-items: end; }
.col-thumb { width: 28px; height: 28px; object-fit: cover; margin-right: 8px; vertical-align: middle; }
.col-scroll { overflow-x: auto; }
.col-actions { display: flex; justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
.col-pos { width: 90px; }
</style>
