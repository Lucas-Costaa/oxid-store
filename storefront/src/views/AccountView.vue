<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  api,
  customer,
  formatCents,
  formatDate,
  logoutCustomer,
  saveCustomerAuth,
  statusMeta,
  storeSettings,
  type AuthResponse,
  type OrderDetail,
  type Paginated,
} from '../lib/api'
import { notify, notifyError } from '../lib/ui'
import { finishSocialLogin, googleEnabled } from '../lib/social'
import GoogleButton from '../components/GoogleButton.vue'
import AddressBook from '../components/account/AddressBook.vue'
import ProfileForm from '../components/account/ProfileForm.vue'
import SecurityForm from '../components/account/SecurityForm.vue'
import PrivacyForm from '../components/account/PrivacyForm.vue'
import AccountSubscriptions from '../components/account/AccountSubscriptions.vue'

const TABS = [
  { id: 'orders', label: 'Pedidos' },
  { id: 'subscriptions', label: 'Assinaturas' },
  { id: 'addresses', label: 'Endereços' },
  { id: 'profile', label: 'Meus dados' },
  { id: 'security', label: 'Segurança' },
]
const route = useRoute()
const router = useRouter()
const tab = computed(() => TABS.find((t) => t.id === route.query.tab)?.id ?? 'orders')

const mode = ref<'login' | 'register'>('login')
const orders = ref<OrderDetail[]>([])
const loading = ref(false)
const loadingOrders = ref(false)

const form = reactive({
  name: '',
  email: '',
  password: '',
  marketing_opt_in: false,
})

async function loadOrders() {
  if (!customer.value) {
    orders.value = []
    return
  }
  loadingOrders.value = true
  try {
    const res = await api<Paginated<OrderDetail>>('/api/v1/storefront/orders?per_page=20')
    orders.value = res.items
  } catch {
    orders.value = []
  } finally {
    loadingOrders.value = false
  }
}

async function submit() {
  loading.value = true
  try {
    const endpoint =
      mode.value === 'login' ? '/api/v1/storefront/auth/login' : '/api/v1/storefront/auth/register'
    const body =
      mode.value === 'login'
        ? { email: form.email, password: form.password }
        : { name: form.name, email: form.email, password: form.password, marketing_opt_in: form.marketing_opt_in }

    const res = await api<AuthResponse>(endpoint, {
      method: 'POST',
      body: JSON.stringify(body),
    })
    await saveCustomerAuth(res)
    form.password = ''
    notify(mode.value === 'login' ? 'Bem-vindo de volta!' : 'Conta criada com sucesso!', 'success')
  } catch (err) {
    notifyError(
      err,
      mode.value === 'login' ? 'Não foi possível entrar' : 'Não foi possível criar a conta',
      'Confira os dados e tente de novo.',
    )
  } finally {
    loading.value = false
  }
}

// Entrada com código enviado por e-mail (configuração da loja).
const loginMode = computed(() => storeSettings.value?.customer_login_mode ?? 'password')
const wantsCode = ref(true)
const useCode = computed(
  () => loginMode.value === 'code' || (loginMode.value === 'both' && wantsCode.value),
)
const challengeId = ref('')
const code = ref('')

async function sendCode() {
  loading.value = true
  try {
    const res = await api<{ challenge_id: string }>('/api/v1/storefront/auth/code/request', {
      method: 'POST',
      body: JSON.stringify({ email: form.email }),
    })
    challengeId.value = res.challenge_id
    code.value = ''
    notify('Enviamos um código para o seu e-mail', 'success')
  } catch (err) {
    notifyError(err, 'Não foi possível enviar o código', 'Confira o e-mail e tente de novo.')
  } finally {
    loading.value = false
  }
}

async function verifyCode() {
  loading.value = true
  try {
    const res = await api<AuthResponse>('/api/v1/storefront/auth/code/verify', {
      method: 'POST',
      body: JSON.stringify({ challenge_id: challengeId.value, code: code.value, marketing_opt_in: form.marketing_opt_in }),
    })
    await saveCustomerAuth(res)
    challengeId.value = ''
    code.value = ''
    notify('Bem-vindo!', 'success')
  } catch (err) {
    notifyError(err, 'Código inválido', 'Confira o código ou peça outro.')
  } finally {
    loading.value = false
  }
}

function backToEmail() {
  challengeId.value = ''
  code.value = ''
}

function logout() {
  logoutCustomer()
  orders.value = []
  notify('Você saiu da sua conta')
}

// Where to go after signing in: a safe path of this store, from `?next=` or the Google round trip.
function safeNext(value: unknown): string | null {
  return typeof value === 'string' && value.startsWith('/') && !value.startsWith('//') ? value : null
}

// Google sends the customer back here with `login_code` or `social_login_error`.
const socialError = ref('')
onMounted(async () => {
  const result = await finishSocialLogin()
  if (result.kind === 'error') {
    socialError.value = result.message
  } else if (result.kind === 'ok') {
    notify('Bem-vindo!', 'success')
    if (result.next !== '/' && result.next !== '/account') router.replace(result.next)
  }
})

watch(
  () => customer.value?.id,
  (id) => {
    const next = safeNext(route.query.next)
    if (id && next && next !== '/account') router.replace(next)
  },
)

// Cobre login, logout e sessão restaurada depois da montagem.
watch(() => customer.value?.id, loadOrders, { immediate: true })
</script>

<template>
  <div class="max-w-3xl mx-auto space-y-8">
    <template v-if="customer">
      <div class="flex flex-wrap items-center justify-between gap-4 pb-6 border-b border-stone-200">
        <div>
          <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Minha conta</p>
          <h1 class="text-3xl font-bold tracking-tight text-stone-900 mt-1">
            Olá, {{ customer.name }}
          </h1>
          <p class="text-sm text-stone-500 font-mono mt-1">{{ customer.email }}</p>
        </div>
        <button
          type="button"
          class="rounded-xl border border-stone-300 bg-white hover:border-stone-900 px-4 py-2 text-sm font-medium cursor-pointer transition-colors"
          @click="logout"
        >
          Sair
        </button>
      </div>

      <nav class="flex gap-1 overflow-x-auto rounded-xl bg-stone-100 p-1 text-xs font-semibold">
        <router-link
          v-for="t in TABS"
          :key="t.id"
          :to="{ query: { tab: t.id } }"
          replace
          class="flex-1 whitespace-nowrap text-center px-3 py-2 rounded-lg transition-colors"
          :class="tab === t.id ? 'bg-white text-stone-900 shadow-2xs' : 'text-stone-500'"
        >
          {{ t.label }}
        </router-link>
      </nav>

      <AccountSubscriptions v-if="tab === 'subscriptions'" :key="customer.id" />
      <AddressBook v-else-if="tab === 'addresses'" :key="customer.id" />
      <ProfileForm v-else-if="tab === 'profile'" :key="customer.id" />
      <div v-else-if="tab === 'security'" :key="customer.id" class="space-y-6">
        <SecurityForm />
        <PrivacyForm />
      </div>

      <section v-else class="bg-white rounded-3xl border border-stone-200 overflow-hidden">
        <div class="px-6 py-4 border-b border-stone-100 flex items-center justify-between">
          <h2 class="font-semibold text-stone-900">Meus Pedidos</h2>
          <span class="text-xs font-mono text-stone-400">{{ orders.length }} pedido(s)</span>
        </div>

        <div v-if="loadingOrders" class="p-6 text-sm text-stone-500">Carregando pedidos...</div>

        <div v-else-if="orders.length === 0" class="p-10 text-center space-y-3">
          <p class="text-sm text-stone-600">Você ainda não fez nenhum pedido.</p>
          <router-link
            to="/catalog"
            class="inline-block rounded-xl bg-red-700 text-on-primary px-5 py-2 text-xs font-semibold"
          >
            Explorar catálogo
          </router-link>
        </div>

        <div v-else class="divide-y divide-stone-100">
          <router-link
            v-for="o in orders"
            :key="o.id"
            :to="`/orders/${o.id}`"
            class="p-5 sm:px-6 flex flex-wrap items-center justify-between gap-3 hover:bg-stone-50"
          >
            <div>
              <div class="font-mono font-semibold text-stone-900">{{ o.order_number }}</div>
              <div class="text-xs text-stone-500 mt-0.5">
                {{ formatDate(o.created_at) }} · {{ o.items.length }} item(ns)
              </div>
              <div v-if="o.unread_from_staff > 0" class="text-xs font-semibold text-red-400 mt-1">
                Nova mensagem da loja
              </div>
            </div>
            <div class="flex items-center gap-3">
              <span class="px-2.5 py-0.5 rounded-full text-xs font-mono border" :class="statusMeta(o.status).tone">
                {{ statusMeta(o.status).label }}
              </span>
              <span class="font-mono font-semibold text-stone-900 tabular-nums">
                {{ formatCents(o.total_cents) }}
              </span>
              <span class="text-xs font-semibold text-stone-900 underline">
                {{ o.status === 'pending_payment' ? 'Pagar' : 'Ver' }}
              </span>
            </div>
          </router-link>
        </div>
      </section>
    </template>

    <section
      v-else-if="useCode"
      class="max-w-md mx-auto bg-white rounded-3xl border border-stone-200 p-7 sm:p-8 space-y-6"
    >
      <div>
        <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Área do cliente</p>
        <h1 class="text-2xl font-bold tracking-tight text-stone-900 mt-1">Entrar com código</h1>
        <p class="text-sm text-stone-500 mt-2">
          {{
            challengeId
              ? `Digite o código de 6 dígitos que enviamos para ${form.email}.`
              : 'Enviamos um código para o seu e-mail. Se ainda não tem conta, ela é criada no primeiro acesso.'
          }}
        </p>
      </div>

      <form v-if="!challengeId" class="space-y-4" @submit.prevent="sendCode">
        <div>
          <label class="field-label">E-mail</label>
          <input
            v-model="form.email"
            type="email"
            required
            autocomplete="email"
            placeholder="voce@exemplo.com"
            class="field"
          />
        </div>
        <label class="flex items-start gap-2 text-sm text-stone-700">
          <input v-model="form.marketing_opt_in" type="checkbox" class="mt-1" />
          Quero receber ofertas e novidades da loja por e-mail
        </label>
        <button
          type="submit"
          :disabled="loading"
          class="w-full rounded-xl bg-red-700 hover:brightness-110 disabled:opacity-40 text-on-primary font-semibold py-3 text-sm cursor-pointer transition-colors"
        >
          {{ loading ? 'Aguarde...' : 'Enviar código' }}
        </button>
      </form>

      <form v-else class="space-y-4" @submit.prevent="verifyCode">
        <div>
          <label class="field-label">Código</label>
          <input
            v-model="code"
            required
            inputmode="numeric"
            autocomplete="one-time-code"
            maxlength="6"
            pattern="[0-9]{6}"
            placeholder="000000"
            class="field text-center font-mono text-lg tracking-[0.4em]"
          />
        </div>
        <button
          type="submit"
          :disabled="loading"
          class="w-full rounded-xl bg-red-700 hover:brightness-110 disabled:opacity-40 text-on-primary font-semibold py-3 text-sm cursor-pointer transition-colors"
        >
          {{ loading ? 'Aguarde...' : 'Entrar' }}
        </button>
        <button
          type="button"
          class="block w-full text-center text-sm text-stone-600 underline cursor-pointer"
          @click="backToEmail"
        >
          Usar outro e-mail ou pedir novo código
        </button>
      </form>

      <template v-if="googleEnabled()">
        <div class="flex items-center gap-3" aria-hidden="true">
          <span class="flex-1 h-px bg-stone-200" /><span class="label">ou</span><span class="flex-1 h-px bg-stone-200" />
        </div>
        <GoogleButton :next="safeNext(route.query.next) ?? '/'" />
      </template>
      <p v-if="socialError" class="rounded border border-red-200 bg-red-50 text-red-400 px-3.5 py-2.5 text-sm" role="alert">{{ socialError }}</p>

      <button
        v-if="loginMode === 'both'"
        type="button"
        class="block w-full text-center text-sm text-stone-600 underline cursor-pointer"
        @click="wantsCode = false"
      >
        Entrar com senha
      </button>
    </section>

    <section
      v-else
      class="max-w-md mx-auto bg-white rounded-3xl border border-stone-200 p-7 sm:p-8 space-y-6"
    >
      <div>
        <p class="text-xs font-mono uppercase tracking-widest text-stone-400">Área do cliente</p>
        <h1 class="text-2xl font-bold tracking-tight text-stone-900 mt-1">
          {{ mode === 'login' ? 'Entrar na conta' : 'Criar nova conta' }}
        </h1>
      </div>

      <div class="grid grid-cols-2 rounded-xl bg-stone-100 p-1 text-xs font-semibold">
        <button
          type="button"
          class="py-2 rounded-lg transition-colors cursor-pointer"
          :class="mode === 'login' ? 'bg-white text-stone-900 shadow-2xs' : 'text-stone-500'"
          @click="mode = 'login'"
        >
          Entrar
        </button>
        <button
          type="button"
          class="py-2 rounded-lg transition-colors cursor-pointer"
          :class="mode === 'register' ? 'bg-white text-stone-900 shadow-2xs' : 'text-stone-500'"
          @click="mode = 'register'"
        >
          Criar conta
        </button>
      </div>

      <form class="space-y-4" @submit.prevent="submit">
        <div v-if="mode === 'register'">
          <label class="field-label">Nome</label>
          <input
            v-model="form.name"
            required
            placeholder="Seu nome"
            class="field"
          />
        </div>
        <div>
          <label class="field-label">E-mail</label>
          <input
            v-model="form.email"
            type="email"
            required
            placeholder="voce@exemplo.com"
            class="field"
          />
        </div>
        <div>
          <label class="field-label">Senha</label>
          <input
            v-model="form.password"
            type="password"
            required
            minlength="8"
            placeholder="Mínimo 8 caracteres"
            class="field"
          />
        </div>
        <label v-if="mode === 'register'" class="flex items-start gap-2 text-sm text-stone-700">
          <input v-model="form.marketing_opt_in" type="checkbox" class="mt-1" />
          Quero receber ofertas e novidades da loja por e-mail
        </label>

        <button
          type="submit"
          :disabled="loading"
          class="w-full rounded-xl bg-red-700 hover:brightness-110 disabled:opacity-40 text-on-primary font-semibold py-3 text-sm cursor-pointer transition-colors"
        >
          {{ loading ? 'Aguarde...' : mode === 'login' ? 'Entrar' : 'Criar conta' }}
        </button>
        <router-link v-if="mode === 'login'" to="/account/forgot-password" class="block text-center text-sm text-stone-600 underline">
          Esqueci minha senha
        </router-link>
        <p v-if="mode === 'login'" class="text-center text-sm text-stone-600">
          Comprou sem criar conta?
          <router-link to="/account/forgot-password" class="font-semibold underline">Crie sua senha</router-link>
          com o mesmo e-mail e veja seus pedidos.
        </p>
        <button
          v-if="loginMode === 'both'"
          type="button"
          class="block w-full text-center text-sm text-stone-600 underline cursor-pointer"
          @click="wantsCode = true"
        >
          Entrar com código por e-mail
        </button>
      </form>

      <template v-if="googleEnabled()">
        <div class="flex items-center gap-3" aria-hidden="true">
          <span class="flex-1 h-px bg-stone-200" /><span class="label">ou</span><span class="flex-1 h-px bg-stone-200" />
        </div>
        <GoogleButton :next="safeNext(route.query.next) ?? '/'" />
      </template>
      <p v-if="socialError" class="rounded border border-red-200 bg-red-50 text-red-400 px-3.5 py-2.5 text-sm" role="alert">{{ socialError }}</p>
    </section>
  </div>
</template>
