// Search titles and descriptions per page. Kept here, not in front matter, because the English
// Markdown is also served to AI assistants by the MCP server.
export const SITE = 'https://docs.oxidstore.com.br'
export const MAIN_SITE = 'https://oxidstore.com.br'

export type PageSeo = { title: string; description: string }

export const PAGES: Record<string, { pt: PageSeo; en: PageSeo }> = {
  index: {
    pt: { title: 'Documentação do OxidStore, e-commerce open source', description: 'Guias para instalar, usar e estender o OxidStore: plataforma de loja virtual de código aberto em Rust, com Docker, API headless, plugins Wasm e MCP.' },
    en: { title: 'OxidStore docs: open-source e-commerce platform', description: 'Guides to install, run and extend OxidStore: an open-source online store platform in Rust with Docker, a headless API, Wasm plugins and MCP.' },
  },
  README: {
    pt: { title: 'Índice da documentação', description: 'Escolha o seu caminho na documentação do OxidStore: dono da loja, desenvolvedor de vitrine, autor de plugins ou contribuidor.' },
    en: { title: 'Documentation index', description: 'Pick your path through the OxidStore docs: store owner, storefront developer, plugin author or core contributor.' },
  },
  DEPLOY_GUIDE: {
    pt: { title: 'Como instalar uma loja virtual com Docker em produção', description: 'Deploy do OxidStore numa VPS, Coolify ou Portainer com Docker Compose: variáveis, HTTPS, e-mail, armazenamento, atualizações e backups.' },
    en: { title: 'Self-host an online store with Docker: deploy guide', description: 'Deploy OxidStore on a VPS, Coolify or Portainer with Docker Compose: environment, HTTPS, e-mail, storage, updates and backups.' },
  },
  OWNER_GUIDE: {
    pt: { title: 'Guia do dono da loja virtual', description: 'Uso diário do painel do OxidStore: catálogo, cupons, pedidos, avaliações, devoluções, clientes, equipe e backups.' },
    en: { title: 'Store owner guide', description: 'Daily use of the OxidStore admin panel: catalog, coupons, orders, reviews, returns, customers, team and backups.' },
  },
  STOREFRONT_GUIDE: {
    pt: { title: 'API headless de e-commerce para criar vitrines', description: 'Crie uma vitrine própria em Vue, React, Next.js, Nuxt ou Astro com a API pública do OxidStore: catálogo, carrinho, checkout e conta do cliente.' },
    en: { title: 'Headless e-commerce API: build your own storefront', description: 'Build a storefront in Vue, React, Next.js, Nuxt or Astro on the public OxidStore API: catalog, cart, checkout and customer account.' },
  },
  API: {
    pt: { title: 'Referência da API REST (OpenAPI)', description: 'Onde encontrar a descrição OpenAPI 3.0 da API do OxidStore, publicada por toda loja em execução.' },
    en: { title: 'REST API reference (OpenAPI)', description: 'Where to find the OpenAPI 3.0 description of the OxidStore API, published by every running store.' },
  },
  PLUGINS_GUIDE: {
    pt: { title: 'Plugins em WebAssembly para loja virtual', description: 'Como criar plugins .oxid para o OxidStore com Extism: pagamento, frete, endereço e armazenamento S3, isolados em sandbox.' },
    en: { title: 'WebAssembly plugins for your online store', description: 'How to write OxidStore .oxid plugins with Extism: payment, shipping, address lookup and S3 storage, sandboxed.' },
  },
  WEBHOOKS_GUIDE: {
    pt: { title: 'Webhooks e eventos de e-commerce', description: 'Eventos e webhooks de saída do OxidStore: payloads, assinatura HMAC-SHA256, novas tentativas e proteção contra SSRF.' },
    en: { title: 'E-commerce webhooks and events', description: 'OxidStore outgoing webhooks and events: payloads, HMAC-SHA256 signatures, retries and SSRF protection.' },
  },
  AI_MCP_GUIDE: {
    pt: { title: 'Administrar a loja virtual com IA (servidor MCP)', description: 'Conecte um assistente de IA compatível com MCP ao OxidStore: tokens com escopo, ferramentas disponíveis e limites de segurança.' },
    en: { title: 'Manage your online store with AI (MCP server)', description: 'Connect an MCP-compatible AI assistant to OxidStore: scoped tokens, available tools and safety limits.' },
  },
  ARCHITECTURE: {
    pt: { title: 'Arquitetura da plataforma em Rust', description: 'Como o OxidStore funciona: um binário com API, painel e vitrine, PostgreSQL, checkout transacional e plugins em sandbox.' },
    en: { title: 'Architecture of the Rust e-commerce core', description: 'How OxidStore works: one binary with API, admin and storefront, PostgreSQL, transactional checkout and sandboxed plugins.' },
  },
  SECURITY: {
    pt: { title: 'Segurança e hardening da loja virtual', description: 'Proteções do OxidStore e checklist de produção: upload de temas, sandbox Wasm, webhooks, tokens e senhas.' },
    en: { title: 'Online store security and hardening', description: 'OxidStore protections and production checklist: theme uploads, Wasm sandbox, webhooks, tokens and passwords.' },
  },
  CONTRIBUTING_GUIDE: {
    pt: { title: 'Como contribuir com o OxidStore', description: 'Ambiente de desenvolvimento do OxidStore com Docker, estrutura do repositório e convenções de Rust e Vue.' },
    en: { title: 'Contributing to OxidStore', description: 'OxidStore development environment with Docker, repository layout and Rust and Vue conventions.' },
  },
  ECOSYSTEM: {
    pt: { title: 'Ecossistema e repositórios do OxidStore', description: 'O núcleo, o tema de exemplo e os plugins do OxidStore: para que serve cada repositório e como eles se conectam.' },
    en: { title: 'OxidStore ecosystem and repositories', description: 'The core, the sample theme and the plugins of OxidStore: what each repository is for and how they connect.' },
  },
  ROADMAP: {
    pt: { title: 'Roadmap do OxidStore', description: 'O que já foi feito e o que está planejado para a plataforma de e-commerce open source OxidStore.' },
    en: { title: 'OxidStore roadmap', description: 'What is done and what is planned for the OxidStore open-source e-commerce platform.' },
  },
}

/** Page name, language and URL path from a published relative path (`en/X.md` or `X.md`). */
export function locate(relativePath: string) {
  const en = relativePath.startsWith('en/')
  const name = (en ? relativePath.slice(3) : relativePath).replace(/\.md$/, '')
  const tail = name === 'index' ? '/' : `/${name}`
  return { lang: en ? ('en' as const) : ('pt' as const), name, ptUrl: `${SITE}${tail}`, enUrl: `${SITE}/en${tail}` }
}

export function headFor(relativePath: string, title: string, description: string): [string, Record<string, string>, string?][] {
  if (relativePath === '404.md') return []
  const { lang, name, ptUrl, enUrl } = locate(relativePath)
  const url = lang === 'en' ? enUrl : ptUrl
  const locale = lang === 'en' ? 'en_US' : 'pt_BR'
  const home = lang === 'en' ? `${SITE}/en/` : `${SITE}/`
  const org = { '@type': 'Organization', '@id': `${MAIN_SITE}/#organization`, name: 'OxidStore', url: `${MAIN_SITE}/`, logo: `${MAIN_SITE}/apple-touch-icon.png`, sameAs: ['https://github.com/oxid-store/oxid-store'] }
  const page = {
    '@type': name === 'index' ? 'WebPage' : 'TechArticle',
    '@id': `${url}#webpage`,
    url,
    headline: title,
    description,
    inLanguage: lang === 'en' ? 'en' : 'pt-BR',
    isPartOf: { '@type': 'WebSite', '@id': `${SITE}/#website`, name: 'OxidStore Docs', url: `${SITE}/` },
    publisher: { '@id': org['@id'] },
  }
  const graph: object[] = [org, page]
  if (name !== 'index') {
    graph.push({
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: lang === 'en' ? 'Documentation' : 'Documentação', item: home },
        { '@type': 'ListItem', position: 2, name: title, item: url },
      ],
    })
  }
  return [
    ['link', { rel: 'canonical', href: url }],
    ['link', { rel: 'alternate', hreflang: 'pt-BR', href: ptUrl }],
    ['link', { rel: 'alternate', hreflang: 'en', href: enUrl }],
    ['link', { rel: 'alternate', hreflang: 'x-default', href: ptUrl }],
    ['meta', { property: 'og:site_name', content: 'OxidStore Docs' }],
    ['meta', { property: 'og:type', content: name === 'index' ? 'website' : 'article' }],
    ['meta', { property: 'og:title', content: title }],
    ['meta', { property: 'og:description', content: description }],
    ['meta', { property: 'og:url', content: url }],
    ['meta', { property: 'og:locale', content: locale }],
    ['meta', { property: 'og:image', content: `${SITE}/og.png` }],
    ['meta', { property: 'og:image:width', content: '1200' }],
    ['meta', { property: 'og:image:height', content: '630' }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
    ['script', { type: 'application/ld+json' }, JSON.stringify({ '@context': 'https://schema.org', '@graph': graph }).replace(/</g, '\\u003c')],
  ]
}

/** https://llmstxt.org summary for AI answer engines. */
export function llmsTxt(): string {
  const list = (lang: 'pt' | 'en') =>
    Object.entries(PAGES).map(([name, p]) => {
      const { ptUrl, enUrl } = locate(`${name}.md`)
      return `- [${p[lang].title}](${lang === 'en' ? enUrl : ptUrl}): ${p[lang].description}`
    })
  return [
    '# OxidStore documentation',
    '',
    `> ${PAGES.index.en.description}`,
    '',
    `- [Website](${MAIN_SITE}/)`,
    '- [Source code](https://github.com/oxid-store/oxid-store)',
    '',
    '## English',
    '',
    ...list('en'),
    '',
    '## Português',
    '',
    ...list('pt'),
    '',
  ].join('\n')
}
