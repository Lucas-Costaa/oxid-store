<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { api, formatDate, logoutCustomer, type MarketingOptIn } from '../../lib/api'

const password = ref('')
const confirmed = ref(false)
const busy = ref(false)
const error = ref('')

const marketing = ref<MarketingOptIn | null>(null)
const savingMarketing = ref(false)
const ORIGINS: Record<string, string> = { signup: 'no cadastro', checkout: 'no checkout', account: 'nesta página' }

onMounted(async () => {
  try {
    marketing.value = await api<MarketingOptIn>('/api/v1/storefront/account/marketing')
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Não foi possível carregar sua preferência'
  }
})

async function setMarketing(event: Event) {
  const input = event.target as HTMLInputElement
  error.value = ''
  savingMarketing.value = true
  try {
    marketing.value = await api<MarketingOptIn>('/api/v1/storefront/account/marketing', {
      method: 'PUT',
      body: JSON.stringify({ opted_in: input.checked }),
    })
  } catch (err) {
    input.checked = !input.checked
    error.value = err instanceof Error ? err.message : 'Não foi possível salvar sua preferência'
  } finally {
    savingMarketing.value = false
  }
}

async function download() {
  error.value = ''
  try {
    const data = await api<unknown>('/api/v1/storefront/account/export')
    const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' }))
    const link = document.createElement('a')
    link.href = url
    link.download = 'meus-dados.json'
    link.click()
    URL.revokeObjectURL(url)
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Não foi possível gerar o arquivo'
  }
}

async function remove() {
  error.value = ''
  busy.value = true
  try {
    await api('/api/v1/storefront/account/delete', { method: 'POST', body: JSON.stringify({ password: password.value }) })
    logoutCustomer()
    localStorage.removeItem('oxidstore_cart_id')
    window.location.assign('/')
  } catch (err) {
    error.value = err instanceof Error ? err.message : 'Não foi possível excluir a conta'
    busy.value = false
  }
}
</script>

<template>
  <section class="bg-white rounded-3xl border border-stone-200 p-6 space-y-5">
    <h2 class="font-semibold text-stone-900">Seus dados</h2>
    <div v-if="marketing" class="space-y-1">
      <label class="flex items-start gap-2 text-sm text-stone-700">
        <input type="checkbox" class="mt-1" :checked="marketing.opted_in" :disabled="savingMarketing" @change="setMarketing" />
        Quero receber ofertas e novidades da loja por e-mail
      </label>
      <p v-if="marketing.changed_at" class="text-xs text-stone-500">
        {{ marketing.opted_in ? 'Autorizado' : 'Retirado' }} {{ ORIGINS[marketing.origin ?? ''] ?? '' }} em {{ formatDate(marketing.changed_at) }}.
      </p>
    </div>
    <button type="button" class="rounded-xl border border-stone-300 hover:border-stone-900 px-4 py-2 text-sm font-medium cursor-pointer" @click="download">
      Baixar meus dados
    </button>

    <form class="space-y-3 max-w-md border-t border-stone-100 pt-5" @submit.prevent="remove">
      <p class="text-sm text-stone-600">
        Excluir a conta apaga seus dados pessoais e não pode ser desfeito. Pedidos são mantidos sem identificação por obrigação fiscal.
      </p>
      <label class="block">
        <span class="field-label">Senha</span>
        <input v-model="password" type="password" required autocomplete="current-password" class="w-full rounded-xl border border-stone-300 px-3.5 py-2.5 text-sm" />
      </label>
      <label class="flex gap-2 text-sm text-stone-700"><input v-model="confirmed" type="checkbox" required /> Quero excluir minha conta</label>
      <p v-if="error" role="alert" class="text-sm text-red-400 bg-red-50 border border-red-200 rounded-xl px-3.5 py-2.5">{{ error }}</p>
      <button type="submit" :disabled="busy || !confirmed" class="rounded-xl bg-red-700 hover:bg-red-800 disabled:opacity-40 text-on-primary font-semibold px-5 py-2.5 text-sm cursor-pointer">
        {{ busy ? 'Excluindo...' : 'Excluir conta' }}
      </button>
    </form>
  </section>
</template>
