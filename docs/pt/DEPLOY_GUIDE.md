# Guia de Deploy em Produção (Donos de Loja e DevOps) {#production-deploy-guide-store-owners-devops}

Este guia cobre a **Jornada 1 (Dono da Loja)** e o deploy em produção da **Jornada 2 (Storefront Customizada)**. Você **não** precisa ter Rust, Node.js ou git instalados no servidor, apenas **Docker** e **Docker Compose**.

---

## 1. Deploy Rápido em Produção (3 Minutos em Qualquer VPS) {#_1-quick-production-deploy-3-minutes-on-any-vps}

No seu servidor (Hetzner, DigitalOcean, Linode, AWS EC2 ou Home Lab), crie uma pasta para a sua loja:

```bash
mkdir -p ~/oxidstore && cd ~/oxidstore
```

Baixe o `docker-compose.yml` oficial:

```bash
curl -O https://raw.githubusercontent.com/oxid-store/oxid-store/main/docker-compose.yml
```

Crie o `.env` com os valores de produção. Execute este bloco no shell: ele gera os segredos e
os grava no arquivo. (`$(openssl ...)` digitado dentro de um arquivo `.env` não é executado.)

```bash
cat > .env <<EOF
LOCO_ENV=production
APP_PORT=5150
APP_HOST=https://shop.yourdomain.com
POSTGRES_USER=oxidstore
POSTGRES_PASSWORD=$(openssl rand -hex 24)
POSTGRES_DB=oxidstore
JWT_SECRET=$(openssl rand -base64 32)
ENCRYPTION_KEY=$(openssl rand -hex 32)
# Optional: check for updates in /admin/settings
GITHUB_REPO=oxid-store/oxid-store
EOF
chmod 600 .env
```

Guarde uma cópia do `.env` em um lugar seguro. Não execute o bloco de novo em uma loja que já existe: os
novos valores não bateriam com a senha do banco de dados, e as credenciais de plugins salvas não poderiam ser lidas.

Suba a stack (baixa a imagem pronta de `ghcr.io/oxid-store/oxid-store:latest`, sem nenhuma compilação):

```bash
docker compose up -d
```

Crie a conta de administrador do Dono da Loja:

```bash
docker exec oxidstore_core /app/oxidstore task create_admin \
  email:owner@yourstore.com \
  password:"<choose-a-strong-password>"
```

Verifique a saúde do serviço:

```bash
curl http://localhost:5150/_ping
```

---

## 2. Colocando Atrás de HTTPS (Caddy, Traefik ou Coolify) {#_2-putting-it-behind-https-caddy-traefik-or-coolify}

Nunca exponha a porta `5150` diretamente na internet pública sem TLS.

### Opção A: Caddy (HTTPS automático com Let's Encrypt) {#option-a-caddy-automatic-let-s-encrypt-https}

```caddyfile
shop.yourdomain.com {
    reverse_proxy localhost:5150
}
```

### Opção B: Coolify / Portainer {#option-b-coolify-portainer}

1. Crie um novo recurso **Docker Compose** no Coolify ou no Portainer.
2. Cole o `docker-compose.yml` e defina `JWT_SECRET`, `ENCRYPTION_KEY` e `POSTGRES_PASSWORD` no painel de variáveis de ambiente.
3. Associe o seu domínio (`shop.yourdomain.com`) ao serviço `core` na porta `5150`. O HTTPS é provisionado automaticamente.

### Segurança de Rede {#network-security}

- **Origens (CORS):** por padrão, só a origem da própria loja pode chamar a API a partir de um navegador.
  Para um frontend em outro domínio, defina `CORS_ALLOW_ORIGINS=https://shop.example.com` (separado por
  vírgulas; `*` permite qualquer origem).
- **Limites de requisições:** por endereço e por minuto, 10 logins, 5 cadastros, 10 trocas de senha e
  20 tentativas de cupom. Um e-mail com 20 senhas erradas em 15 minutos fica bloqueado pelo resto
  desse período. As chamadas bloqueadas recebem HTTP `429`. `RATE_LIMIT_ENABLED=false` desliga os limites.
- **Proxy reverso:** o endereço do cliente só é lido de `X-Forwarded-For` quando a conexão
  vem de um endereço de rede privada, como acontece com Caddy, Traefik ou Coolify no mesmo servidor.
  Não publique a porta `5150` na internet.

---

## 3. Deploy de uma Storefront Customizada (Setup Headless) {#_3-deploying-a-custom-storefront-headless-setup}

Se você criou um frontend próprio (Next.js, Nuxt, Vue, Astro) seguindo o [Guia da Storefront](./STOREFRONT_GUIDE.md):

1. Faça o deploy do **OxidStore Core** na sua VPS em `https://api.yourdomain.com` (ele também serve o `/admin` para a sua equipe).
2. Faça o deploy da sua Storefront customizada na **Vercel**, **Cloudflare Pages**, **Netlify** ou em um container próprio em `https://yourdomain.com`.
3. Configure a URL base da API no seu frontend (por exemplo, `NEXT_PUBLIC_API_URL=https://api.yourdomain.com`).
4. Na inicialização, a sua storefront busca `GET /api/v1/storefront/settings` para herdar automaticamente nome da loja, moeda, idioma e unidades.

---

## 4. Armazenamento de Mídia em Produção (S3 / Cloudflare R2 / MinIO) {#_4-media-storage-in-production-s3-cloudflare-r2-minio}

Por padrão, as imagens enviadas ficam em `storage/media/` (`local-storage`). Para escala de produção e entrega via CDN:

1. Compile ou baixe o `s3-storage.oxid` (veja o [Guia de Plugins WebAssembly](./PLUGINS_GUIDE.md)).
2. Envie o arquivo em **Admin → Plugins** (`/admin/plugins`).
3. Configure as credenciais do seu bucket Cloudflare R2, AWS S3 ou MinIO/RustFS próprio (criptografadas no PostgreSQL com **AES-256-GCM**).
4. Ative o plugin: cada novo upload vai direto para o seu bucket.

---

## E-mail e Login do Admin {#e-mail-and-admin-sign-in}

Configure o envio em **Admin → Segurança e e-mail** (`/admin/security`): host SMTP, porta, criptografia,
usuário, senha e remetente. A senha é guardada criptografada. Um plugin `email` ativo substitui o SMTP.
Envie uma mensagem de teste antes de depender dele. Defina `APP_HOST` com o endereço público da loja: ele
é usado nos links enviados por e-mail.

A loja envia por e-mail códigos de login, links de redefinição de senha e, a menos que você desligue, atualizações de pedidos.

### Códigos de login {#sign-in-codes}

Em um dispositivo que não conhece, o Admin pede um código de 6 dígitos depois da senha. O código
vale por 10 minutos e 5 tentativas. Um dispositivo lembrado dispensa o código por 30 dias; revogue dispositivos
na mesma página. Trocar a senha pelo link de redefinição esquece todos os dispositivos.

| `ADMIN_LOGIN_CODE` | Quando o código é pedido |
| :--- | :--- |
| `auto` (padrão) | Em produção, quando o envio de e-mail está configurado. Sempre em desenvolvimento. |
| `on` | Sempre |
| `off` | Nunca |

Sem envio de e-mail, uma loja em produção no modo `auto` entra só com a senha,
e o painel avisa isso.

### Quando o e-mail está fora do ar {#when-e-mail-is-down}

Informe e-mail e senha no Admin e depois emita um código no servidor:

```bash
docker exec oxidstore_core /app/oxidstore task admin_login_code email:owner@yourstore.com
```

`ADMIN_LOGIN_CODE_IN_LOG=true` também grava códigos e links de redefinição de senha no log. Em produção ele fica
desligado por padrão, porque anula o segundo passo para qualquer pessoa que consiga ler os logs. Ligue-o
só enquanto você corrige o envio. Em desenvolvimento eles são sempre gravados no log.

---

## Mecanismos de Busca e Crawlers de IA {#search-engines-and-ai-crawlers}

Defina `APP_HOST` com o endereço público da loja: os links canônicos, o sitemap e o feed de produtos
usam esse valor. Depois envie `https://yourstore.com/sitemap.xml` aos consoles de busca e,
para vender no Google, ligue **Admin → Plugins → Google Merchant Center** (desligado por padrão) e adicione
`https://yourstore.com/feeds/products.xml` lá.

**Admin → Configurações → Permitir rastreadores de IA** controla as regras de IA no `robots.txt` e se
o `llms.txt` é publicado. O `robots.txt` é um pedido: bots que o ignoram exigem um bloqueio no seu proxy
ou CDN.

---

## Privacidade {#privacy}

Em **Admin → Privacidade** escreva a política de privacidade e os termos (a loja não traz nenhum: peça uma
revisão para o seu negócio) e cadastre scripts de análise ou marketing. Eles só carregam depois que o
visitante consente. Os registros de consentimento guardam um identificador aleatório do navegador, a escolha e a versão da política,
sem endereço IP.

O aceite de marketing é uma escolha separada, na conta do cliente, desligada por padrão e guardada com
data e origem (cadastro, checkout ou página da conta). A página do cliente no Admin mostra o aceite, a
loja não pode alterá-lo, e ele entra na cópia dos dados e sai com a exclusão da conta.

O cliente exclui a conta na storefront, ou você faz isso na página do cliente no Admin.
Nomes, e-mail, documento, telefone, endereços, carrinhos e mensagens de pedidos são apagados. Os pedidos permanecem com seus
valores, itens e região (CEP, cidade, estado, país). Isso não pode ser desfeito. Existem cópias também
nos seus backups, logs, provedor de e-mail, gateway de pagamento e receptores de webhook: trate-as de acordo com a sua
política.

---

## 5. A Pasta de Storage {#_5-the-storage-folder}

Todo arquivo que a loja guarda fica em uma única pasta, montada em `/data/storage`:

| Pasta | Conteúdo |
| :--- | :--- |
| `media/` | Uploads mantidos localmente, servidos em `/media/...` |
| `plugins/` | Plugins `.oxid` instalados e suas versões anteriores |
| `themes/` | Tema da storefront enviado e suas versões anteriores |
| `logs/` | Logs da aplicação, um arquivo JSON por dia (também impressos no console) |

Só `media/` é acessível por HTTP. Os logs podem conter dados pessoais: restrinja quem os lê.
`LOG_MAX_FILES` (padrão 14) define quantos arquivos diários são mantidos, e `LOG_TO_FILE=false` desliga
os arquivos.

Por padrão, a pasta é o volume Docker `oxidstore_storage`.

### Migrando do layout de três volumes {#upgrading-from-the-three-volume-layout}

Baixe o `docker-compose.yml` atual e depois execute `docker compose pull && docker compose up -d`.
Na primeira inicialização, o core copia mídia, plugins e temas para as novas pastas. Os arquivos e
volumes antigos não são apagados. Remova-os só depois de conferir a loja e fazer um backup.

Se você mantém um arquivo compose antigo que define `PLUGINS_PATH` ou `STOREFRONT_PATH`, essas pastas
continuam sendo usadas.

### Usando uma pasta do host {#using-a-folder-on-the-host}

```bash
mkdir -p storage
docker compose down
# Existing install only: bring the current files
docker run --rm -v oxidstore_storage:/from:ro -v "$PWD/storage":/to alpine cp -a /from/. /to/
# The core runs as user 10001
sudo chown -R 10001:10001 storage
echo 'STORAGE_DIR=./storage' >> .env
docker compose up -d
```

Crie a pasta antes de iniciar: se o Docker a criar, ela pertence ao `root` e o core não consegue
escrever nela.

---

## 6. Atualizações e Backups {#_6-updating-backups}

### Atualização Manual (Padrão Recomendado) {#manual-update-recommended-default}

```bash
docker compose pull
docker compose up -d
```

As migrations rodam automaticamente na inicialização (`auto_migrate`).

### Atualizações com 1 Clique em `/admin/settings` (Opcional) {#optional-1-click-updates-from-admin-settings}

Se você quer disparar as atualizações direto pelo painel Admin, inicie com o perfil `auto-update` (sidecar Watchtower):

```bash
# In .env:
UPDATE_WEBHOOK_URL=http://updater:8080/v1/update
UPDATE_WEBHOOK_TOKEN=your_random_updater_secret

# Start with updater sidecar:
docker compose --profile auto-update up -d
```

### Backup do Banco de Dados {#database-backup}

```bash
docker exec oxidstore_postgres pg_dump -U oxidstore oxidstore > backup_$(date +%F).sql
```

### Backup dos Arquivos {#files-backup}

```bash
docker run --rm -v oxidstore_storage:/data:ro -v "$PWD":/backup alpine \
  tar czf /backup/storage_$(date +%F).tar.gz -C /data .
```

Com `STORAGE_DIR`, arquive essa pasta no lugar. Guarde também uma cópia do `.env`: sem a
`ENCRYPTION_KEY`, as credenciais de plugins salvas não podem ser lidas.

### Restauração {#restore}

Em um servidor com o mesmo `.env` e `docker-compose.yml`, restaure em um banco de dados vazio:

```bash
docker compose up -d postgres
docker exec -i oxidstore_postgres psql -U oxidstore -d oxidstore < backup_YYYY-MM-DD.sql
docker run --rm -v oxidstore_storage:/data -v "$PWD":/backup alpine \
  tar xzf /backup/storage_YYYY-MM-DD.tar.gz -C /data
docker compose up -d
```

Teste uma restauração antes de precisar dela.
