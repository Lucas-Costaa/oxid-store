<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { api, logoutCustomer } from '../lib/api'
import { notifyError } from '../lib/ui'

const route = useRoute()
const resetting = computed(() => route.name === 'reset-password')
const token = computed(() => (typeof route.query.token === 'string' ? route.query.token : ''))
const email = ref('')
const password = ref('')
const done = ref(false)
const sending = ref(false)

watch(resetting, () => {
  done.value = false
})

async function submit() {
  sending.value = true
  try {
    if (resetting.value) {
      await api('/api/v1/storefront/auth/password/reset', {
        method: 'POST',
        body: JSON.stringify({ token: token.value, password: password.value }),
      })
      // A new password ends every open session.
      logoutCustomer()
      password.value = ''
    } else {
      await api('/api/v1/storefront/auth/password/forgot', {
        method: 'POST',
        body: JSON.stringify({ email: email.value }),
      })
    }
    done.value = true
  } catch (err) {
    notifyError(err, 'Não foi possível concluir', 'Tente de novo.')
  } finally {
    sending.value = false
  }
}
</script>

<template>
  <section class="max-w-md mx-auto bg-white rounded-3xl border border-stone-200 p-7 sm:p-8 space-y-6">
    <h1 class="text-2xl font-bold tracking-tight text-stone-900">
      {{ resetting ? 'Criar sua senha' : 'Criar ou recuperar senha' }}
    </h1>

    <p v-if="done" role="status" class="text-sm text-stone-700">
      {{
        resetting
          ? 'Senha salva. Entre com a nova senha.'
          : 'Se houver conta ou compra com esse e-mail, o link chegará em instantes.'
      }}
    </p>

    <form v-else class="space-y-4" @submit.prevent="submit">
      <label v-if="resetting" class="block">
        <span class="field-label">Nova senha (mínimo 8 caracteres)</span>
        <input v-model="password" type="password" required minlength="8" autocomplete="new-password" class="field" />
      </label>
      <label v-else class="block">
        <span class="field-label">E-mail</span>
        <input v-model="email" type="email" required autocomplete="email" class="field" />
      </label>
      <button type="submit" :disabled="sending" class="w-full rounded-xl bg-red-700 hover:brightness-110 disabled:opacity-40 text-on-primary font-semibold px-5 py-2.5 text-sm cursor-pointer transition-colors">
        {{ sending ? 'Enviando...' : resetting ? 'Salvar nova senha' : 'Enviar link' }}
      </button>
    </form>

    <router-link to="/account" class="inline-block text-sm text-stone-600 underline">Voltar para a conta</router-link>
  </section>
</template>
