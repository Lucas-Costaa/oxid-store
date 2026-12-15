<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
import type { GatewayCard } from '../lib/api'
import { loadMercadoPago, type MpField } from '../lib/mercadopago'

/**
 * Card fields served by Mercado Pago inside their own frames: the number, expiry and code never
 * reach the store. `tokenize` turns them into the one-time token the server charges.
 */
const props = defineProps<{ publicKey: string; document: string }>()

const holder = ref('')
const failure = ref('')
let mp: Awaited<ReturnType<typeof loadMercadoPago>> | null = null
let fields: MpField[] = []
let bin = ''

onMounted(async () => {
  try {
    mp = await loadMercadoPago(props.publicKey)
    const style = { fontSize: '14px' }
    const number = mp.fields.create('cardNumber', { placeholder: '0000 0000 0000 0000', style }).mount('mp-card-number')
    number.on('binChange', (data) => (bin = data.bin ?? ''))
    fields = [
      number,
      mp.fields.create('expirationDate', { placeholder: 'MM/AA', style }).mount('mp-card-expiry'),
      mp.fields.create('securityCode', { placeholder: 'CVV', style }).mount('mp-card-cvv'),
    ]
  } catch {
    failure.value = 'Não foi possível carregar o formulário do cartão. Recarregue a página.'
  }
})
onBeforeUnmount(() => fields.forEach((f) => f.unmount()))

/** Throws with a message for the customer when the card cannot be used. */
async function tokenize(installments: number, totalCents: number): Promise<GatewayCard> {
  const invalid = new Error('Confira os dados do cartão.')
  if (!mp || !bin || holder.value.trim().length < 2) throw invalid
  const { results } = await mp.getPaymentMethods({ bin })
  const brand = results.find((m) => m.payment_type_id === 'credit_card')?.id
  if (!brand) throw new Error('Este cartão não é aceito. Tente outro cartão de crédito.')
  if (installments > 1) {
    // The store already worked out the total; the gateway must not add interest on top of it.
    const [plan] = await mp.getInstallments({ amount: (totalCents / 100).toFixed(2), bin })
    const cost = plan?.payer_costs.find((c) => c.installments === installments)
    if (!cost || cost.installment_rate > 0) {
      throw new Error('Este cartão não permite esse parcelamento. Escolha menos parcelas.')
    }
  }
  const digits = props.document.replace(/[^0-9A-Za-z]/g, '')
  const token = await mp.fields
    .createCardToken({
      cardholderName: holder.value.trim(),
      identificationType: digits.length > 11 ? 'CNPJ' : 'CPF',
      identificationNumber: digits,
    })
    .catch(() => null)
  if (!token?.id) throw invalid
  return { token: token.id, brand }
}
defineExpose({ tokenize })
</script>

<template>
  <fieldset class="space-y-3" aria-label="Dados do cartão">
    <p v-if="failure" role="alert" class="text-sm text-red-700">{{ failure }}</p>
    <div>
      <span class="field-label">Número do cartão</span>
      <div id="mp-card-number" class="field mp-field"></div>
    </div>
    <div>
      <label class="field-label" for="mp-card-name">Nome impresso no cartão</label>
      <input id="mp-card-name" v-model="holder" required maxlength="100" autocomplete="cc-name" class="field" />
    </div>
    <div class="grid grid-cols-2 gap-3">
      <div>
        <span class="field-label">Validade</span>
        <div id="mp-card-expiry" class="field mp-field"></div>
      </div>
      <div>
        <span class="field-label">Código de segurança</span>
        <div id="mp-card-cvv" class="field mp-field"></div>
      </div>
    </div>
    <p class="text-xs text-stone-500">Os dados do cartão vão direto para o Mercado Pago e não passam pela loja.</p>
  </fieldset>
</template>

<style scoped>
/* The gateway's frame fills the box that looks like the other inputs. */
.mp-field { height: 44px; padding-top: 0; padding-bottom: 0; background: #fff; }
.mp-field :deep(iframe) { width: 100%; height: 100%; }
</style>
