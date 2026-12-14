import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { defineConfig, type DefaultTheme } from 'vitepress'
import { PAGES, SITE, headFor, llmsTxt, locate } from './seo'
import { searchLocalesFix } from './searchLocales'

const EDIT = 'https://github.com/oxid-store/oxid-store/edit/main/docs/:path'

type Dict = {
  home: string
  deploy: string
  storefront: string
  plugins: string
  security: string
  ai: string
  contribute: string
  groups: [string, string, string]
  items: Record<string, string>
}

const pt: Dict = {
  home: 'Início',
  deploy: 'Deploy',
  storefront: 'Vitrine',
  plugins: 'Plugins',
  security: 'Segurança',
  ai: 'IA e MCP',
  contribute: 'Contribuir',
  groups: ['01 · Visão geral', '02 · Jornadas', '03 · Operação com IA'],
  items: {
    README: 'Índice da documentação',
    ARCHITECTURE: 'Arquitetura do core',
    ROADMAP: 'Roadmap',
    SECURITY: 'Segurança e hardening',
    OWNER_GUIDE: 'Lojista · Uso diário',
    DEPLOY_GUIDE: 'Lojista · Deploy em produção',
    STOREFRONT_GUIDE: 'Dev de vitrine · API headless',
    API: 'Referência da API · OpenAPI',
    PLUGINS_GUIDE: 'Autor de plugin · Wasm (.oxid)',
    WEBHOOKS_GUIDE: 'Integrações · Webhooks e eventos',
    CONTRIBUTING_GUIDE: 'Contribuidor do core · Dev do sistema',
    AI_MCP_GUIDE: 'Administração com IA (MCP)',
  },
}

const en: Dict = {
  home: 'Home',
  deploy: 'Deploy',
  storefront: 'Storefront',
  plugins: 'Plugins',
  security: 'Security',
  ai: 'AI & MCP',
  contribute: 'Contribute',
  groups: ['01 · Overview', '02 · User Journeys', '03 · AI-Native Operations'],
  items: {
    README: 'Documentation Index',
    ARCHITECTURE: 'Core Architecture',
    ROADMAP: 'Roadmap',
    SECURITY: 'Security & Hardening',
    OWNER_GUIDE: 'Store Owner · Daily Use',
    DEPLOY_GUIDE: 'Store Owner · Production Deploy',
    STOREFRONT_GUIDE: 'Storefront Dev · Headless API',
    API: 'API Reference · OpenAPI',
    PLUGINS_GUIDE: 'Plugin Author · Wasm (.oxid)',
    WEBHOOKS_GUIDE: 'Integrations · Webhooks & Events',
    CONTRIBUTING_GUIDE: 'Core Contributor · System Dev',
    AI_MCP_GUIDE: 'AI Administration (MCP)',
  },
}

function nav(d: Dict, p: string): DefaultTheme.NavItem[] {
  return [
    { text: d.home, link: `${p}/` },
    { text: d.deploy, link: `${p}/DEPLOY_GUIDE` },
    { text: d.storefront, link: `${p}/STOREFRONT_GUIDE` },
    { text: d.plugins, link: `${p}/PLUGINS_GUIDE` },
    { text: d.security, link: `${p}/SECURITY` },
    { text: d.ai, link: `${p}/AI_MCP_GUIDE` },
    { text: d.contribute, link: `${p}/CONTRIBUTING_GUIDE` },
  ]
}

function sidebar(d: Dict, p: string): DefaultTheme.SidebarItem[] {
  const it = (k: string) => ({ text: d.items[k], link: `${p}/${k}` })
  return [
    { text: d.groups[0], items: ['README', 'ARCHITECTURE', 'ROADMAP', 'SECURITY'].map(it) },
    {
      text: d.groups[1],
      items: [
        'OWNER_GUIDE',
        'DEPLOY_GUIDE',
        'STOREFRONT_GUIDE',
        'API',
        'PLUGINS_GUIDE',
        'WEBHOOKS_GUIDE',
        'CONTRIBUTING_GUIDE',
      ].map(it),
    },
    { text: d.groups[2], items: [it('AI_MCP_GUIDE')] },
  ]
}

// English sources live at docs/X.md and are published under /en/.
// Internal absolute links in them ("/DEPLOY_GUIDE") must gain the /en prefix.
const EN_PREFIX = /^\/(?!en\/|en$|\/)(?=([A-Z][A-Z_]*)?(?:[#?]|$))/

export default defineConfig({
  base: '/',
  title: 'OxidStore',
  appearance: 'force-dark',
  ignoreDeadLinks: true,
  // Also gives the sitemap its <lastmod>. The docs workflow checks out full history.
  lastUpdated: true,
  cleanUrls: true,
  sitemap: { hostname: SITE },

  vite: { plugins: [searchLocalesFix()] },

  rewrites: {
    'pt/:rest*': ':rest*',
    ':page.md': 'en/:page.md',
  },

  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/logo.svg' }],
    ['meta', { name: 'theme-color', content: '#A31C1B' }],
    ['link', { rel: 'preconnect', href: 'https://fonts.googleapis.com' }],
    ['link', { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' }],
    [
      'link',
      {
        rel: 'stylesheet',
        href: 'https://fonts.googleapis.com/css2?family=Archivo+Black&family=JetBrains+Mono:wght@400;500&family=Noto+Sans+JP:wght@300;700&family=Space+Grotesk:wght@400;500;600;700&display=swap',
      },
    ],
  ],

  locales: {
    root: {
      label: 'Português',
      lang: 'pt-BR',
      description:
        'E-commerce open source, Docker-first, headless-first e nativo para IA, feito com Rust, Loco.rs e WebAssembly.',
      themeConfig: {
        nav: nav(pt, ''),
        sidebar: sidebar(pt, ''),
        editLink: { pattern: EDIT, text: 'Editar esta página no GitHub' },
        outline: { level: [2, 3], label: 'Nesta página' },
        docFooter: { prev: 'Anterior', next: 'Próxima' },
        footer: {
          message: 'OXIDSTORE · RUST · LOCO.RS · EXTISM WASM · MCP NATIVO',
          copyright: 'Plataforma de e-commerce open source',
        },
        lastUpdated: { text: 'Atualizado em' },
        darkModeSwitchLabel: 'Aparência',
        lightModeSwitchTitle: 'Mudar para o tema claro',
        darkModeSwitchTitle: 'Mudar para o tema escuro',
        sidebarMenuLabel: 'Menu',
        returnToTopLabel: 'Voltar ao topo',
        langMenuLabel: 'Idioma',
        skipToContentLabel: 'Pular para o conteúdo',
        notFound: {
          title: 'PÁGINA NÃO ENCONTRADA',
          quote: 'Esta página não existe ou mudou de lugar.',
          linkLabel: 'voltar ao início',
          linkText: 'Voltar ao início',
        },
      },
    },
    en: {
      label: 'English',
      lang: 'en-US',
      link: '/en/',
      description:
        'Open-source, Docker-first, headless-first, and AI-native e-commerce built with Rust, Loco.rs, and WebAssembly.',
      themeConfig: {
        nav: nav(en, '/en'),
        sidebar: sidebar(en, '/en'),
        editLink: { pattern: EDIT, text: 'Edit this page on GitHub' },
        outline: { level: [2, 3], label: 'On this page' },
        docFooter: { prev: 'Previous', next: 'Next' },
        footer: {
          message: 'OXIDSTORE · RUST · LOCO.RS · EXTISM WASM · NATIVE MCP',
          copyright: 'Open-Source E-Commerce Platform',
        },
        darkModeSwitchLabel: 'Appearance',
        sidebarMenuLabel: 'Menu',
        returnToTopLabel: 'Return to top',
        langMenuLabel: 'Change language',
        skipToContentLabel: 'Skip to content',
        lastUpdated: { text: 'Last updated' },
      },
    },
  },

  themeConfig: {
    logo: '/logo.svg',
    siteTitle: 'OXIDSTORE',

    socialLinks: [{ icon: 'github', link: 'https://github.com/oxid-store/oxid-store' }],

    search: {
      provider: 'local',
      options: {
        locales: {
          root: {
            translations: {
              button: { buttonText: 'Buscar', buttonAriaLabel: 'Buscar na documentação' },
              modal: {
                displayDetails: 'Mostrar detalhes',
                resetButtonTitle: 'Limpar busca',
                backButtonTitle: 'Fechar busca',
                noResultsText: 'Nenhum resultado para',
                footer: {
                  selectText: 'selecionar',
                  selectKeyAriaLabel: 'enter',
                  navigateText: 'navegar',
                  navigateUpKeyAriaLabel: 'seta para cima',
                  navigateDownKeyAriaLabel: 'seta para baixo',
                  closeText: 'fechar',
                  closeKeyAriaLabel: 'esc',
                },
              },
            },
          },
          en: {
            translations: {
              button: { buttonText: 'Search', buttonAriaLabel: 'Search the docs' },
              modal: {
                displayDetails: 'Display detailed list',
                resetButtonTitle: 'Reset search',
                backButtonTitle: 'Close search',
                noResultsText: 'No results for',
                footer: {
                  selectText: 'to select',
                  navigateText: 'to navigate',
                  closeText: 'to close',
                },
              },
            },
          },
        },
      },
    },

    outline: { level: [2, 3] },
  },

  transformHead({ pageData, title, description }) {
    // relativePath is the published (rewritten) path: en/X.md or X.md
    return headFor(pageData.relativePath, pageData.title || title, description)
  },

  buildEnd({ outDir }) {
    writeFileSync(join(outDir, 'llms.txt'), llmsTxt())
  },

  transformPageData(pageData) {
    const { lang, name } = locate(pageData.relativePath)
    const seo = PAGES[name]?.[lang]
    if (seo) {
      pageData.title = seo.title
      pageData.description = seo.description
      // No "| OxidStore" suffix on titles that already name the product.
      if (seo.title.includes('OxidStore')) pageData.titleTemplate = false
    }

    // Frontmatter links (home hero/features) of English pages: add /en prefix.
    if (!pageData.relativePath.startsWith('en/')) return
    const fm = pageData.frontmatter
    const fix = (l: unknown) => (typeof l === 'string' && EN_PREFIX.test(l) ? '/en' + l : l)
    if (fm.hero?.actions) for (const a of fm.hero.actions) a.link = fix(a.link)
    if (fm.features) for (const f of fm.features) f.link = fix(f.link)
  },

  markdown: {
    config(md) {
      const orig =
        md.renderer.rules.link_open ||
        ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options))
      md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
        // realPath is the source file: docs/X.md (English) or docs/pt/X.md
        const src: string = env.realPath || env.path || ''
        if (src && !src.includes('/docs/pt/')) {
          const t = tokens[idx]
          const href = t.attrGet('href')
          if (href && EN_PREFIX.test(href)) t.attrSet('href', '/en' + href)
        }
        return orig(tokens, idx, options, env, self)
      }
    },
  },
})
