---
layout: home

hero:
  name: OxidStore
  text: E-commerce em Rust, Headless e Nativo para IA
  tagline: Um único binário com Admin e Storefront embutidos, plugins WebAssembly isolados (.oxid) e um servidor MCP nativo — feito para entrar no ar em minutos e crescer sem dor.
  image:
    src: /logo.svg
    alt: Logo da OxidStore
  actions:
    - theme: brand
      text: Deploy em produção
      link: /DEPLOY_GUIDE
    - theme: alt
      text: API da Storefront
      link: /STOREFRONT_GUIDE
    - theme: alt
      text: Contribuir com o core
      link: /CONTRIBUTING_GUIDE

features:
  - title: 01 · Dono da loja (deploy em produção)
    details: Rode a OxidStore em qualquer VPS, Coolify ou Portainer com um único docker-compose.yml que baixa a imagem pronta do GHCR — sem compilar Rust, com HTTPS automático e atualizações opcionais com 1 clique.
    link: /DEPLOY_GUIDE
    linkText: Ler o guia de deploy →
  - title: 02 · Desenvolvedor de storefront (headless)
    details: Suba a API da OxidStore localmente em segundos via Docker e construa uma storefront própria em Next.js, Nuxt, Vue, Astro ou mobile — com valores em centavos inteiros, checkout ACID e documentação legível por IA.
    link: /STOREFRONT_GUIDE
    linkText: Ler o guia da storefront →
  - title: 03 · Autor de plugins (Wasm .oxid)
    details: Crie gateways de pagamento, calculadoras de frete, buscas de endereço ou drivers de armazenamento S3/R2/MinIO isolados em sandbox, em Rust, Go ou TypeScript com Extism — empacotados como ZIPs .oxid com segredos criptografados em AES-256-GCM.
    link: /PLUGINS_GUIDE
    linkText: Ler o guia de plugins →
  - title: 04 · Contribuidor do core (desenvolvimento do sistema)
    details: Clone o monorepo e desenvolva o backend Rust/Loco.rs, as migrations do SeaORM, o Admin em Vue 3 e a Storefront embutida com hot-reload dentro do Docker — sem instalar nenhuma toolchain no host.
    link: /CONTRIBUTING_GUIDE
    linkText: Ler o guia do contribuidor →
---
