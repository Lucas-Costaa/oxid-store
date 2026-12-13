import MiniSearch from 'minisearch'
import type { Plugin } from 'vite'

/**
 * VitePress picks the local-search locale from the SOURCE path of each page,
 * so with `rewrites` (docs/*.md -> /en/*, docs/pt/* -> /*) every page lands in
 * the "root" index. This plugin splits that index by published URL: "root"
 * keeps only the Portuguese pages, a new "en" index keeps only /en/ pages.
 */
const MAP = '/@localSearchIndex'
const ROOT = '/@localSearchIndexroot'
const EN = '/@localSearchIndexen'

const OPTIONS = { fields: ['title', 'titles', 'text'], storeFields: ['title', 'titles'] }

async function filtered(json: string, keepEnglish: boolean): Promise<string> {
  const ms = MiniSearch.loadJSON(json, OPTIONS)
  const drop: string[] = []
  for (const id of Object.values(JSON.parse(json).documentIds) as string[]) {
    if (String(id).startsWith('/en/') !== keepEnglish) drop.push(id)
  }
  for (const id of drop) ms.discard(id)
  await ms.vacuum({ batchSize: 1_000_000, batchWait: 0 })
  return JSON.stringify(ms)
}

const unwrap = (code: string): string => JSON.parse(code.replace(/^export default /, '').replace(/;\s*$/, ''))

export function searchLocalesFix(): Plugin {
  let full: string | undefined
  return {
    name: 'oxid:search-locales',
    enforce: 'post',
    async transform(code, id) {
      if (id === MAP) {
        if (code.includes('@localSearchIndexen')) return
        return code.replace(
          /export default \{/,
          `export default {"en": () => import('@localSearchIndexen'),`,
        )
      }
      if (id === ROOT) {
        full = unwrap(code)
        return `export default ${JSON.stringify(await filtered(full, false))}`
      }
      if (id === EN) {
        if (!full) await this.load({ id: ROOT })
        return `export default ${JSON.stringify(await filtered(full as string, true))}`
      }
    },
  }
}
