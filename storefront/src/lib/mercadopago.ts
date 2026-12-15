/** The parts of MercadoPago.js v2 the checkout uses. */
export interface MpField {
  mount(containerId: string): MpField
  unmount(): void
  on(event: 'binChange', callback: (data: { bin?: string | null }) => void): void
}
interface MercadoPagoSdk {
  fields: {
    create(type: 'cardNumber' | 'expirationDate' | 'securityCode', options: Record<string, unknown>): MpField
    createCardToken(data: Record<string, string>): Promise<{ id?: string }>
  }
  getPaymentMethods(params: { bin: string }): Promise<{ results: { id: string; payment_type_id: string }[] }>
  getInstallments(params: { amount: string; bin: string }): Promise<
    { payer_costs: { installments: number; installment_rate: number }[] }[]
  >
}
declare global {
  interface Window {
    MercadoPago?: new (publicKey: string, options: { locale: string }) => MercadoPagoSdk
  }
}

// A fixed address: a plugin only chooses the provider, never which script the checkout runs.
const SDK_URL = 'https://sdk.mercadopago.com/js/v2'
let loading: Promise<void> | null = null

function loadScript(): Promise<void> {
  loading ??= new Promise((resolve, reject) => {
    const script = document.createElement('script')
    script.src = SDK_URL
    script.onload = () => resolve()
    script.onerror = () => {
      loading = null
      script.remove()
      reject(new Error('sdk'))
    }
    document.head.appendChild(script)
  })
  return loading
}

export async function loadMercadoPago(publicKey: string): Promise<MercadoPagoSdk> {
  await loadScript()
  if (!window.MercadoPago) throw new Error('sdk')
  return new window.MercadoPago(publicKey, { locale: 'pt-BR' })
}
