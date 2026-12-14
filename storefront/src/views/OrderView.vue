<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  resolveMediaUrl,
  addToCart,
  customer,
  formatCents,
  formatDate,
  getOrder,
  orderAction,
  sendOrderMessage,
  statusMeta,
  storeSettings,
  type OrderDetail,
} from '../lib/api'
import { askConfirm, notify } from '../lib/ui'
import OrderAfterSales from '../components/order/OrderAfterSales.vue'
import OrderChat from '../components/order/OrderChat.vue'
import OrderDownloads from '../components/order/OrderDownloads.vue'
import OrderPayment from '../components/order/OrderPayment.vue'

const STEPS = ['pending_payment', 'paid', 'processing', 'shipped', 'delivered']

const route = useRoute()
const router = useRouter()
const order = ref<OrderDetail | null>(null)
const error = ref('')
const reordering = ref(false)
const confirming = ref(false)
const cancelling = ref(false)
const asked = ref(false)

const orderId = computed(() => String(route.params.id))
const step = computed(() => STEPS.indexOf(order.value?.status ?? ''))
const address = computed(() => {
  const a = order.value?.shipping_address ?? {}
  const line = (...keys: string[]) => keys.map((k) => a[k]).filter(Boolean).join(', ')
  return [line('recipient_name', 'phone'), line('street', 'number', 'complement'), line('neighborhood', 'city', 'state'), line('zip')].filter(Boolean)
})

async function load() {
  if (!customer.value) {
    order.value = null
    return
  }
  try {
    order.value = await getOrder(orderId.value)
    error.value = ''
  } catch {
    if (!order.value) error.value = 'Pedido não encontrado.'
  }
}

async function markReceived() {
  if (!order.value) return
  confirming.value = true
  try {
    order.value = await orderAction(order.value.id, 'received')
    notify('Obrigado por avisar! Se algo não estiver certo, você pode pedir a devolução aqui.', 'success')
  } catch (err) {
    notify(err instanceof Error ? err.message : 'Não foi possível confirmar agora', 'error')
  } finally {
    confirming.value = false
  }
}

/** Pago e ainda não em preparo: o cliente cancela e o valor é estornado. */
async function cancelPaid() {
  if (!order.value) return
  const ok = await askConfirm({
    title: 'Cancelar este pedido?',
    message: `O valor de ${formatCents(order.value.total_cents)} será estornado pelo meio de pagamento. Isso não dá para desfazer.`,
    confirmLabel: 'Cancelar e estornar',
    cancelLabel: 'Voltar',
    danger: true,
  })
  if (!ok) return
  cancelling.value = true
  try {
    order.value = await orderAction(order.value.id, 'cancel')
    notify('Pedido cancelado. O estorno foi pedido ao meio de pagamento.', 'success')
  } catch (err) {
    notify(err instanceof Error ? err.message : 'Não foi possível cancelar agora', 'error')
    await load()
  } finally {
    cancelling.value = false
  }
}

/** Já em preparo: só a loja decide, então o pedido de cancelamento vai pela conversa do pedido. */
async function askCancel() {
  if (!order.value) return
  cancelling.value = true
  try {
    await sendOrderMessage(order.value.id, 'Pedido de cancelamento: gostaria de cancelar este pedido.')
    asked.value = true
    notify('Pedido de cancelamento enviado. A loja responde pela conversa do pedido.', 'success')
  } catch (err) {
    notify(err instanceof Error ? err.message : 'Não foi possível enviar agora', 'error')
  } finally {
    cancelling.value = false
  }
}

/** Preços e estoque são os atuais: o pedido cancelado não é reaberto. */
async function buyAgain() {
  if (!order.value) return
  reordering.value = true
  let missing = 0
  try {
    for (const item of order.value.items) {
      try {
        await addToCart(item.variant_id, item.quantity)
      } catch {
        missing++
      }
    }
    if (missing === order.value.items.length) {
      notify('Os itens deste pedido não estão mais disponíveis')
      return
    }
    if (missing) notify(`${missing} item(ns) indisponível(is) ficaram de fora`)
    router.push('/cart')
  } finally {
    reordering.value = false
  }
}

watch([() => customer.value?.id, orderId], () => {
  order.value = null
  load()
}, { immediate: true })

let timer: ReturnType<typeof setInterval>
onMounted(() => {
  timer = setInterval(() => {
    const status = order.value?.status
    if (!document.hidden && status && status !== 'delivered' && status !== 'canceled') load()
  }, 10000)
})
onBeforeUnmount(() => clearInterval(timer))
</script>

<template>
  <div class="max-w-3xl mx-auto space-y-6">
    <router-link to="/account" class="text-xs font-mono uppercase text-stone-500 hover:text-stone-900">← Meus pedidos</router-link>

    <p v-if="!customer" class="text-sm text-stone-600">
      <router-link :to="{ path: '/account', query: { next: route.path } }" class="font-semibold underline">Entre na sua conta</router-link> para ver o pedido.
      Comprou sem criar conta?
      <router-link to="/account/forgot-password" class="font-semibold underline">Crie sua senha</router-link>
      com o e-mail da compra.
    </p>
    <p v-else-if="error" class="text-sm text-red-400">{{ error }}</p>
    <p v-else-if="!order" class="text-sm text-stone-500">Carregando pedido...</p>

    <template v-else>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 class="text-2xl font-mono font-bold text-stone-900">{{ order.order_number }}</h1>
          <p class="text-xs text-stone-500 mt-1">{{ formatDate(order.created_at) }}</p>
        </div>
        <span class="px-3 py-1 rounded-full text-xs font-mono font-semibold border" :class="statusMeta(order.status).tone">
          {{ statusMeta(order.status).label }}
        </span>
      </div>

      <ol v-if="step >= 0" class="grid grid-cols-5 gap-2 text-[11px] text-center">
        <li v-for="(s, i) in STEPS" :key="s" class="space-y-1.5">
          <div class="h-1.5 rounded-full" :class="i <= step ? 'bg-stone-900' : 'bg-stone-200'" />
          <span :class="i <= step ? 'text-stone-900 font-semibold' : 'text-stone-400'">{{ statusMeta(s).label }}</span>
        </li>
      </ol>

      <OrderPayment v-if="order.status === 'pending_payment'" :order="order" @changed="load" />

      <section v-if="order.status === 'shipped'" class="bg-white rounded-3xl border border-stone-200 p-6 flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-stone-600">Seu pedido chegou? Avise a loja para concluir a compra.</p>
        <button type="button" :disabled="confirming" class="rounded-xl bg-red-700 disabled:opacity-40 text-on-primary px-5 py-2.5 text-sm font-semibold cursor-pointer" @click="markReceived">
          {{ confirming ? 'Confirmando...' : 'Recebi meu pedido' }}
        </button>
      </section>

      <section v-if="order.status === 'paid'" class="bg-white rounded-3xl border border-stone-200 p-6 flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-stone-600">Mudou de ideia? Você pode cancelar até o pedido entrar em preparo, e o valor pago é estornado.</p>
        <button type="button" :disabled="cancelling" class="rounded-xl border border-stone-300 hover:border-red-600 hover:text-red-400 disabled:opacity-40 px-5 py-2.5 text-sm font-semibold cursor-pointer" @click="cancelPaid">
          {{ cancelling ? 'Cancelando...' : 'Cancelar pedido' }}
        </button>
      </section>

      <section v-if="order.status === 'processing'" class="bg-white rounded-3xl border border-stone-200 p-6 flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-stone-600">
          {{ asked ? 'Pedido de cancelamento enviado. A loja responde pela conversa deste pedido.' : 'Seu pedido já está em preparo. Para cancelar, peça à loja: ela decide e responde pela conversa.' }}
        </p>
        <button v-if="!asked && storeSettings?.customer_messages_enabled !== false" type="button" :disabled="cancelling" class="rounded-xl border border-stone-300 hover:border-stone-500 disabled:opacity-40 px-5 py-2.5 text-sm font-semibold cursor-pointer" @click="askCancel">
          {{ cancelling ? 'Enviando...' : 'Pedir cancelamento' }}
        </button>
      </section>

      <OrderDownloads :order-id="order.id" :status="order.status" />

      <section
        v-if="order.license_keys && order.license_keys.length > 0"
        class="bg-white rounded-3xl border border-stone-200 p-6 space-y-3"
      >
        <h2 class="text-sm font-mono uppercase tracking-wider text-stone-400">Suas chaves de licença</h2>
        <ul class="divide-y divide-stone-100">
          <li
            v-for="k in order.license_keys"
            :key="k.id"
            class="py-3 flex flex-wrap items-center justify-between gap-3"
          >
            <div class="min-w-0">
              <div class="text-sm font-mono text-stone-900 break-all">{{ k.key }}</div>
              <div v-if="k.product_title" class="text-xs text-stone-500">{{ k.product_title }}</div>
            </div>
            <span v-if="k.revoked" class="text-xs text-stone-500">Revogada</span>
          </li>
        </ul>
      </section>

      <section v-if="order.status === 'canceled'" class="bg-white rounded-3xl border border-stone-200 p-6 flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-stone-600">Pedido cancelado. Você pode recolocar os itens no carrinho.</p>
        <button type="button" :disabled="reordering" class="rounded-xl bg-red-700 disabled:opacity-40 text-on-primary px-5 py-2.5 text-sm font-semibold cursor-pointer" @click="buyAgain">
          {{ reordering ? 'Adicionando...' : 'Comprar novamente' }}
        </button>
      </section>

      <section class="bg-white rounded-3xl border border-stone-200 p-6 space-y-2 text-sm">
        <div v-for="item in order.items" :key="item.id" class="flex items-center justify-between gap-3 text-stone-600">
          <component
            :is="item.product_slug ? 'router-link' : 'div'"
            :to="item.product_slug ? `/p/${item.product_slug}` : undefined"
            class="flex items-center gap-3 min-w-0"
            :class="item.product_slug ? 'hover:underline' : ''"
          >
            <span class="w-11 h-11 rounded-lg bg-stone-100 border border-stone-200 overflow-hidden shrink-0">
              <img v-if="item.image_url" :src="resolveMediaUrl(item.image_url)" alt="" class="w-full h-full object-cover" />
            </span>
            <span>{{ item.title_snapshot }} <span class="text-xs font-mono text-stone-400">× {{ item.quantity }}</span></span>
          </component>
          <span class="font-mono text-stone-900 tabular-nums">{{ formatCents(item.unit_price_cents * item.quantity) }}</span>
        </div>
        <div v-if="order.discount_cents > 0" class="flex justify-between text-emerald-700 pt-3 border-t border-stone-100">
          <span>Desconto</span><span class="font-mono">−{{ formatCents(order.discount_cents) }}</span>
        </div>
        <div class="flex justify-between text-stone-600">
          <span>Frete</span><span class="font-mono">{{ formatCents(order.shipping_cents) }}</span>
        </div>
        <div v-if="(order.installment_fee_cents ?? 0) > 0" class="flex justify-between text-stone-600">
          <span>Juros do parcelamento ({{ order.installments }}x)</span><span class="font-mono">{{ formatCents(order.installment_fee_cents ?? 0) }}</span>
        </div>
        <div class="flex justify-between font-semibold text-stone-900 pt-2 border-t border-stone-100">
          <span>Total</span><span class="font-mono">{{ formatCents(order.total_cents) }}</span>
        </div>
      </section>

      <section v-if="order.invoice" class="bg-white rounded-3xl border border-stone-200 p-6 text-sm space-y-2">
        <h2 class="font-semibold text-stone-900">Nota fiscal</h2>
        <p v-if="order.invoice.status === 'canceled'" class="text-stone-600">Esta nota fiscal foi cancelada.</p>
        <p v-if="order.invoice.number" class="text-stone-600">
          Número <span class="font-mono">{{ order.invoice.number }}</span>
          <template v-if="order.invoice.series">, série <span class="font-mono">{{ order.invoice.series }}</span></template>
        </p>
        <p v-if="order.invoice.access_key" class="text-stone-600">
          Chave de acesso <span class="font-mono break-all">{{ order.invoice.access_key }}</span>
        </p>
        <div v-if="order.invoice.status === 'authorized' && (order.invoice.danfe_url || order.invoice.xml_url)" class="flex flex-wrap gap-3 pt-1">
          <a v-if="order.invoice.danfe_url" :href="order.invoice.danfe_url" target="_blank" rel="noopener noreferrer" class="rounded-xl border border-stone-300 hover:border-stone-500 px-4 py-2 font-semibold">Baixar DANFE (PDF)</a>
          <a v-if="order.invoice.xml_url" :href="order.invoice.xml_url" target="_blank" rel="noopener noreferrer" class="rounded-xl border border-stone-300 hover:border-stone-500 px-4 py-2 font-semibold">Baixar XML</a>
        </div>
      </section>

      <section v-if="address.length" class="bg-white rounded-3xl border border-stone-200 p-6 text-sm">
        <h2 class="font-semibold text-stone-900 mb-2">Entrega</h2>
        <p v-for="line in address" :key="line" class="text-stone-600">{{ line }}</p>
      </section>

      <OrderAfterSales :key="order.id" :order="order" />

      <OrderChat v-if="storeSettings?.customer_messages_enabled !== false" :key="order.id" :order-id="order.id" />
    </template>
  </div>
</template>
