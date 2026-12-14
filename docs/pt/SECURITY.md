# Arquitetura de Segurança e Guia de Hardening {#security-architecture-hardening-guide}

Segurança em uma plataforma de e-commerce é inegociável. Este documento explica como o **OxidStore** protege a sua **Storefront (vitrine)**, os **Plugins WebAssembly**, os **Pagamentos/Webhooks**, os **Tokens MCP de IA** e a **Infraestrutura de Produção**, e lista as responsabilidades exatas de donos de loja, desenvolvedores de storefront e autores de plugins.

---

## 1. Segurança da Storefront (uploads `.zip` e frontends headless) {#_1-storefront-security-zip-uploads-headless-frontends}

### Proteções nativas {#built-in-protections}
- **Uploads somente para admin:** `POST /api/v1/admin/storefront/theme/upload` e `DELETE /api/v1/admin/storefront/theme` exigem um **JWT de Admin** válido (extractor `AuthAdmin`).
- **Prevenção de ZIP-Slip e path traversal:** cada caminho de arquivo dentro de um `.zip` enviado é sanitizado componente por componente; `..`, caminhos absolutos, `__MACOSX` e prefixos de unidade são rejeitados antes de qualquer coisa tocar o disco.
- **Proteção contra ZIP-Bomb:** os uploads têm limites rígidos de **50 MB compactado**, **25 MB por arquivo**, **100 MB total descompactado** e **2.000 arquivos no máximo**, e são extraídos em um diretório de staging isolado antes de substituir `/data/storefront`.
- **Proteção de rotas reservadas:** o handler curinga da Storefront (`spa.rs`) se recusa explicitamente a sobrescrever `/api/*`, `/admin*`, `/media/*`, `/_ping` e `/_health`.
- **Headers de segurança:** todas as respostas servidas da Storefront incluem:
  - `X-Content-Type-Options: nosniff` (bloqueia XSS por MIME-sniffing)
  - `Referrer-Policy: strict-origin-when-cross-origin`
  - `X-Frame-Options: SAMEORIGIN` nas respostas HTML (bloqueia clickjacking)

### Limite de confiança importante para storefronts personalizadas {#important-trust-boundary-for-custom-storefronts}
> **Aviso:** um `.zip` de Storefront servido na **mesma origem** que `/admin` executa JavaScript na mesma origem do navegador. **Nunca envie um tema `.zip` de terceiros não confiável** sem antes revisar o código-fonte. Se você quer isolamento estrito de origem entre a Storefront e o `/admin`, hospede a Storefront em um domínio separado (por exemplo, `shop.seudominio.com`) apontando para `api.seudominio.com`.

### Entrar com Google (clientes) {#sign-in-with-google-customers}

- **Vínculo apenas por e-mail verificado.** Uma conta Google só é associada a um cliente existente
  pelo e-mail quando o `id_token` traz `email_verified: true`. Uma identidade já vinculada (`provider` e
  `sub`) sempre vence a correspondência por e-mail, então uma troca posterior de e-mail no Google não move a
  conta. Uma conta Google com e-mail não verificado ou ausente não cria nada e não vincula nada.
  Clientes criados dessa forma não têm senha utilizável. Contas bloqueadas e e-mails que pertencem
  à equipe (admin ou operador) são recusados como nos outros logins e nunca são vinculados.
- **Open redirect e vazamento de token.** O `return_to` precisa estar no endereço da loja ou em
  `CORS_ALLOW_ORIGINS`. O token de sessão nunca vai em uma URL: o redirecionamento leva um `login_code`
  de um minuto e uso único, guardado com hash, trocado em `POST /storefront/auth/exchange`.
- **Verificações do provedor.** `state`, o verifier do PKCE e o `nonce` ficam no servidor, valem 10
  minutos e são usados uma única vez. O `id_token` precisa ser RS256, verificado com as chaves do Google,
  com emissor, audiência, expiração e nonce corretos.
- **Sem SSRF pelas configurações.** Os endereços do Google são fixos no código. Existe uma sobrescrita
  para testes (`SOCIAL_LOGIN_TEST_OIDC_URL`), mas ela é ignorada quando `LOCO_ENV=production` e não pode
  ser definida pelo Admin nem pela API.
- **Segredo.** O Client Secret é colado no Admin, guardado criptografado com `ENCRYPTION_KEY`
  e nunca devolvido pela API ou pelo MCP, nem escrito nos logs ou no log de auditoria.
- **Contas pré-registradas (pre-hijack).** Registrar-se com senha não verifica o e-mail,
  então alguém poderia registrar um endereço que não é seu e esperar o dono usar o Google. Quando
  o Google se vincula a um cliente existente cujo e-mail nunca foi comprovado (a loja registra uma prova
  quando o cliente entra com o código enviado por e-mail, redefine a senha por e-mail ou entra com o
  Google), o vínculo, a remoção da senha (substituída por uma que ninguém conhece) e o encerramento de todas as
  sessões e redefinições de senha pendentes acontecem em uma única transação. A senha e os tokens do atacante
  param de funcionar; o dono mantém a conta pelo Google ou pelo código enviado por e-mail. Contas que
  já tinham uma conta Google vinculada contam como comprovadas; toda outra conta com senha é tratada como
  não comprovada uma vez.
- **CSRF de login.** O `start` exige um `binding` (32 a 128 caracteres seguros para URL, aleatórios, gerados pelo
  tema e guardados em `sessionStorage`). Apenas o hash SHA-256 dele é guardado com o `state`, copiado para
  o `login_code` e comparado em tempo constante no `exchange`. Um `login_code` obtido em outro
  navegador, por exemplo por um link que um atacante envia, é inútil sem o binding. Um binding ausente ou
  errado responde como um código inválido, e o código é consumido.

---

## 2. Sandbox de plugins WebAssembly (`.oxid`) {#_2-webassembly-plugin-sandbox-oxid}

Todo plugin de terceiros executa dentro de um **sandbox WebAssembly do Extism** isolado: os plugins têm acesso **zero** ao sistema de arquivos do host, à conexão com o PostgreSQL, às variáveis de ambiente ou a qualquer memória fora do próprio heap linear do Wasm.

### Proteções nativas {#built-in-protections-1}
- **Limites rígidos de recursos:**
  - **Timeout de execução:** no máximo `10 seconds` por invocação (`WASM_EXEC_TIMEOUT_MS`).
  - **Limite de memória linear:** no máximo `64 MB` por invocação (`1024` páginas Wasm) para evitar ataques de DoS por falta de memória (OOM).
- **Allowlist de rede com negação por padrão (`allowed_hosts`):**
  - Se um plugin não declara hosts, **todas as requisições HTTP de saída são bloqueadas**.
  - Os endpoints de metadados de nuvem (`169.254.169.254`, `metadata.google.internal`, `metadata.goog`, `100.100.100.200`) são **bloqueados incondicionalmente** para evitar o roubo de credenciais por SSRF na AWS/GCP/Azure.
- **Segredos criptografados em repouso (`AES-256-GCM`):**
  - Todas as configurações de plugins (chaves de API, segredos de S3, segredos de webhook) são criptografadas no PostgreSQL com **AES-256-GCM**, usando um nonce aleatório de 96 bits a cada gravação.
  - Em `LOCO_ENV=production`, o OxidStore **se recusa** a criptografar ou descriptografar se `ENCRYPTION_KEY` estiver ausente ou tiver menos de 16 caracteres.

### Revisão de instalação, segredos e conteúdo de terceiros {#install-review-secrets-and-third-party-content}
- O Admin mostra domínios, funções exigidas e SHA-256 antes de qualquer coisa ser gravada. A revisão **não** prova que o código é seguro, e os pacotes não são assinados.
- Configurações secretas (`secret: true` ou `type: password`) nunca são devolvidas pela API do Admin nem pelo MCP. O próprio plugin ainda as recebe.
- O `AGENTS.md` é escrito pelo autor do plugin e pode ser lido por agentes de IA. Revise-o em busca de prompt injection antes de ativar o plugin.
- A aba **Testar** do Admin chama serviços externos reais. Ela se limita a plugins de `address` e `shipping`.
- `GET /api/v1/storefront/address/{zip}` é público e **não tem limite de requisições**. Adicione um no seu proxy reverso.

### Histórico de versões {#version-history}
- O rollback de plugin verifica os arquivos guardados contra o hash registrado.
- O histórico de temas fica em `.oxid-versions/` dentro de `storage/themes/` e nunca é servido por HTTP.

### Regras para autores de plugins de pagamento (webhooks) {#rules-for-payment-plugin-authors-webhooks}
- **Sempre verifique as assinaturas de webhook dentro de `handle_webhook`!** O Core passa os `headers` brutos e os bytes brutos do `body` + o seu `config` criptografado (que contém o segredo de assinatura do webhook) para o seu plugin Wasm. Verifique a assinatura HMAC-SHA256 / Stripe-Signature / MercadoPago antes de retornar `WebhookAction::MarkPaid`.
- **Nunca confie em webhooks não autenticados em produção:** o OxidStore desativa automaticamente o provedor nativo `pix-mock` sempre que `LOCO_ENV=production` (a menos que seja explicitamente sobrescrito com `ENABLE_MOCK_PAYMENTS=true` em staging).

### Hardening dos webhooks de saída {#outbound-webhooks-hardening}
- **Gerenciamento somente por admin:** `/api/v1/admin/webhooks` exige o papel `admin` (usuários `operator` recebem HTTP `403`).
- **Segredos de assinatura criptografados:** os segredos (`whsec_...`) são criptografados com **AES-256-GCM** usando `ENCRYPTION_KEY` e revelados uma única vez, na criação ou na rotação.
- **Assinaturas HMAC-SHA256:** cada entrega assina `"{timestamp}.{raw_body}"` em `X-OxidStore-Signature`, junto com `X-OxidStore-Timestamp` e `X-OxidStore-Event-Id`.
- **Bloqueio de SSRF e redirecionamentos:** destinos que resolvem para endereços de loopback, privados ou link-local são recusados tanto no cadastro quanto dentro do resolvedor HTTP no momento da entrega; redirecionamentos HTTP nunca são seguidos. Deixe `WEBHOOKS_ALLOW_PRIVATE_TARGETS` sem definir ou como false em produção.
- **Payloads sanitizados:** hashes de senha, tokens e segredos nunca são incluídos nos payloads de eventos de domínio ou de webhooks.

---

### Plugins de integração {#integration-plugins}

- Eventos, ações e acessos a dados declarados são mostrados na instalação. Pedir mais exige
  uma nova revisão.
- Os plugins devolvem ações de uma lista fechada. O core valida cada uma, limita a 50 por
  chamada e registra o plugin como autor no log de auditoria.
- Nenhuma ação movimenta dinheiro nem aprova uma devolução.
- `order_details` compartilha e-mail e endereço do cliente com o plugin, que pode enviá-los aos
- `invoice_data` compartilha também o CPF ou CNPJ. É aprovado à parte e limita o plugin aos hosts exatos
  que o dono aprovou. O endereço de `oauth_callback` é público: o plugin confere o `state`. Chaves de
  armazenamento do plugin que começam com `secret:` são cifradas no banco.

  domínios em `permissions`. Instale apenas plugins em que você confia e cite-os na sua política de privacidade.
- O endereço do webhook de entrada é público; o plugin precisa verificar quem enviou.

---

## 3. Autenticação, senhas e tokens MCP de IA {#_3-authentication-passwords-ai-mcp-tokens}

- **Hash de senhas:** as senhas de usuários e admins usam hash **Argon2id**.
- **Tokens de sessão:** **JWT HS512** assinado, usando um `JWT_SECRET` codificado em Base64 (expiração de 24h em produção).
- **Tokens de API MCP (`oxid_mcp_...`):**
  - Gerados com aleatoriedade criptograficamente segura, exibidos **uma única vez** na criação e guardados no PostgreSQL exclusivamente como **hashes SHA-256**.
  - **Escopos de menor privilégio** aplicados por ferramenta (`catalog`, `orders`, `customers`, `discounts`, `plugins`, `webhooks`, `after_sales`, `system`). Revogue qualquer token imediatamente em `/admin/ai`.
  - Operações destrutivas em massa (como excluir produtos ou apagar dados) ficam intencionalmente fora das ferramentas MCP padrão.

---

### Papéis da equipe {#team-roles}

- Dois papéis: `admin` (tudo) e `operator` (catálogo, pedidos, clientes, cupons, mídia).
  Instalar ou configurar plugins, temas, configurações da loja, páginas legais, tokens de IA, webhooks,
  e-mail, reembolsos, aplicar e desfazer importações, exportar e excluir dados de clientes, o log de auditoria e a
  equipe exigem `admin`; operadores recebem `403`.
- Alterar o papel, o acesso ou a senha de um membro encerra as sessões dele e esquece os dispositivos. Um
  admin não pode alterar o próprio papel ou acesso, então a loja sempre mantém pelo menos um admin.
- Tokens de IA pertencem à loja, não a uma pessoa: revise-os quando alguém sair.

### Login do Admin e recuperação de senha {#admin-sign-in-and-password-recovery}

- A API do Admin aceita apenas tokens emitidos pelo login do Admin; um token de storefront de um usuário admin
  é recusado.
- Os códigos de login são guardados com hash (Argon2id), expiram em 10 minutos, aceitam 5 tentativas e são
  limitados a 5 por admin a cada 15 minutos.
- Dispositivos lembrados e links de redefinição são guardados apenas como hashes SHA-256. Uma redefinição de senha aumenta a
  versão do token do usuário, o que encerra as sessões e esquece os dispositivos.
- O "Esqueci minha senha" responde da mesma forma, quer o e-mail exista ou não.
- O log de auditoria registra que um código foi emitido, usado, e que um dispositivo foi lembrado ou revogado, nunca o
  código em si.

---

### Metadados de página {#page-metadata}

O texto do catálogo escrito no HTML da storefront é escapado, os dados estruturados não conseguem fechar a tag
`<script>` e os endereços públicos vêm de `APP_HOST`, nunca da requisição.

---

### Avaliações de produtos e upload de fotos {#product-reviews-and-photo-uploads}

- Desligado por padrão. Apenas um cliente logado que tenha um pedido pago, em processamento, enviado ou entregue
  com o produto pode avaliá-lo; o servidor confere isso a cada gravação, uma avaliação por cliente e
  produto (`UNIQUE` no banco de dados), e a avaliação de outra pessoa responde `404`.
- Nada é público antes de o dono aprovar. As listas públicas mostram apenas o primeiro nome e a inicial do
  sobrenome, nunca o e-mail. Produtos em rascunho e arquivados não expõem avaliações.
- O texto é simples: caracteres de controle são descartados e qualquer coisa que pareça uma tag HTML é recusada.
  Os temas ainda assim devem exibi-lo como texto, nunca como HTML.
- Fotos: no máximo 3 por avaliação, 5 MB cada; o tipo é decidido pelos primeiros bytes (JPEG, PNG, WebP,
  GIF), nunca pelo nome do arquivo nem pelo `Content-Type`, então SVG, HTML e scripts são recusados. EXIF, XMP e
  comentários de JPEG, e os chunks de texto, EXIF e hora de PNG, são removidos (WebP e GIF são guardados como enviados).
  Os arquivos são guardados no provedor de armazenamento ativo em `reviews/<review>/<id>.<ext>`; o endereço
  não é secreto, então a foto de uma avaliação ainda não aprovada pode ser acessada por quem souber o link exato.
- Limites: avaliações por endereço (20 por hora) e por cliente (10 por hora); fotos por endereço (30 por
  hora) e por cliente (15 por hora). Os contadores são por processo, como os demais limites.
- Excluir ou anonimizar um cliente apaga as avaliações e os arquivos de foto dele, e a exportação de dados lista
  as avaliações dele.
- MCP: o escopo `reviews` cobre a moderação. O texto das avaliações é entrada não confiável para um agente.

### Dados pessoais {#personal-data}

- A exclusão de conta exige a senha e anonimiza tudo em uma única transação, inclusive as cópias na fila de eventos,
  nas entregas de webhook e no log de auditoria. O `customer.deleted` avisa as integrações para fazerem o mesmo.
- Apenas os pedidos vinculados à conta são exportados ou anonimizados. Pedidos de convidado não são associados por e-mail,
  porque os endereços de e-mail não são verificados.
- Scripts de rastreamento precisam ser `https` e aceitam apenas atributos `data-*`.

---

## 4. Banco de dados e integridade do checkout {#_4-database-checkout-integrity}

- **Consultas parametrizadas:** o SeaORM usa consultas SQL parametrizadas em todo lugar, eliminando SQL injection.
- **Bloqueio ACID de estoque e cupons:** o checkout bloqueia as linhas de `product_variants` e `discounts` com `SELECT ... FOR UPDATE` dentro de uma única transação do PostgreSQL, evitando venda acima do estoque e condições de corrida em cupons.
- **Centavos inteiros (`i64`):** todos os preços, descontos, taxas de frete e totais são calculados no servidor em centavos inteiros, a partir das linhas do banco de dados e dos plugins de frete ativos; `discount_cents` e `shipping_cents` enviados pelo cliente são ignorados, e `POST /api/v1/storefront/shipping/rates` prefere a configuração `store_settings.shipping_origin_zip` do lado do servidor.
- **Trilha de auditoria somente leitura (`audit_logs`):** as mutações feitas pelo Admin e pelo MCP (catálogo, variações, preços, estoque, coleções, descontos, pedidos, bloqueio de clientes, configurações, plugins, temas e tokens de API), bem como as mudanças de estoque, são registradas no PostgreSQL com diffs de antes/depois apenas dos campos alterados. Senhas, tokens brutos e segredos de plugins são sanitizados e nunca persistidos. `GET /api/v1/admin/audit-logs` e `GET /api/v1/admin/variants/{id}/stock-history` exigem o papel `admin` (operadores recebem `403`) e não expõem endpoints de edição nem de exclusão.

---

## 5. Checklist de segurança para produção {#_5-production-security-checklist}

Antes de abrir a sua loja para clientes reais:

1. **Defina `LOCO_ENV=production`**: desativa o `pix-mock`, desativa o log de consultas SQL, exige uma `ENCRYPTION_KEY` forte e oculta os backtraces de debug.
2. **Gere segredos aleatórios únicos no `.env`:**
   - `JWT_SECRET=$(openssl rand -base64 32)`
   - `ENCRYPTION_KEY=$(openssl rand -hex 24)`
   - `POSTGRES_PASSWORD=$(openssl rand -hex 24)`
3. **Termine o TLS/HTTPS em um proxy reverso** (Caddy, Traefik, Nginx, Coolify ou Cloudflare): nunca sirva o Admin ou o checkout em HTTP puro.
4. **Restrinja o CORS em `core/config/production.yaml`** (ou no seu proxy reverso) ao domínio exato da(s) sua(s) storefront(s), em vez de `*`, quando usar um frontend externo.
5. **Mantenha o PostgreSQL privado**: não exponha a porta `5432` para a internet pública (o `docker-compose.yml` padrão já mantém o Postgres estritamente na rede interna do Docker).
6. **Revise os plugins `.oxid` e as storefronts `.zip`** antes de instalá-los em produção.
7. **Conceda escopos MCP mínimos**: por exemplo, dê a um agente de IA que escreve no catálogo apenas o escopo `catalog`, não `orders` nem `plugins`.
