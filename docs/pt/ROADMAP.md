# Roadmap {#roadmap}

Trabalho planejado, em ordem de execução. Nada aqui está disponível até aparecer nos outros guias.

## Regra do produto {#product-rule}

O core guarda os dados, as regras de negócio e os eventos que toda loja precisa. Tudo o que
conversa com um serviço externo específico (transportadora, ERP, gateway de pagamento, fornecedor de e-mail) é um plugin.
Protocolos abertos que qualquer provedor aceita, como o SMTP, pertencem ao core.

O OxidStore quer ser uma plataforma de e-commerce padrão: segura, feita para escalar, gerenciada com IA e
personalizada somente por plugins e storefronts, nunca por um fork do core.

## Fase 1 · Estrutura (concluída) {#phase-1-·-structure-done}

- [x] **Pasta `storage` única** montada em `/data/storage`, com `media/`, `plugins/`, `themes/`
  e `logs/`. O `/media` serve apenas `media/`. Os arquivos dos volumes antigos são copiados na primeira inicialização,
  sem apagar a origem.
- [x] **Arquivos de log** com rotação em `storage/logs/`, além do console.
- [x] **Arquivos de rotas:** `core/src/routes/api.rs` e `web.rs`. Os controllers ficam só com os handlers. As URLs
  não mudam.

Concluída quando: uma instalação existente é atualizada sem perder arquivos, nenhum log é acessível por HTTP e a
lista de rotas antes e depois é idêntica.

## Fase 2 · Fundamentos (concluída) {#phase-2-·-foundations-done}

- [x] CI em todo pull request: testes do backend, builds do Admin e da storefront, migrations para cima e para baixo.
- [x] Guia de deploy em produção: gerar segredos com comandos de shell (um arquivo `.env` não executa
  `$(openssl ...)`), partir dos valores de produção, fazer backup e restauração do banco de dados, de `storage/` e
  da `ENCRYPTION_KEY`.
- [x] Correções na documentação: o passo `CHANGE_ME_BASE64` e a contagem e os escopos das ferramentas MCP no
  README, e `PLUGIN_ENCRYPTION_KEY` no guia de arquitetura.
- [x] CORS restrito em produção e limite de requisições, começando pela autenticação.
- [x] Contrato de licença de contribuidor, changelog e uma política para reportar vulnerabilidades.
- [x] Confirmar como `POST /storefront/carts` trata uma moeda enviada pelo cliente e corrigir se necessário.

## Fase 3 · E-mail e segurança da conta (concluída) {#phase-3-·-e-mail-and-account-security-done}

- [x] Envio por SMTP no core, configurado no Admin, mais um tipo de plugin `email` para APIs de fornecedores.
- [x] Código de login do Admin em um dispositivo novo: 6 dígitos, 10 minutos, 5 tentativas, guardado com hash.
- [x] "Lembrar este dispositivo" por 30 dias, com uma lista para revogar dispositivos.
- [x] O código aparece no log em desenvolvimento. Em produção, só com
  `ADMIN_LOGIN_CODE_IN_LOG=true` (desligado por padrão, com um aviso no Admin).
- [x] Comando no servidor que emite um código quando o e-mail está fora do ar.
- [x] Recuperação de senha e e-mail transacional para pedidos.

## Fase 4 · SEO e GEO (mecanismos de busca e mecanismos de resposta de IA) (concluída) {#phase-4-·-seo-and-geo-search-engines-and-ai-answer-engines-done}

Os temas continuam estáticos (Vue ou qualquer outra stack) e continuam sendo enviados como um `.zip`.

- [x] O core renderiza title, description e as tags Open Graph no `index.html` do tema.
- [x] Dados estruturados de produtos e da organização, e o texto das páginas como HTML igual ao que os
  clientes veem.
- [x] `sitemap.xml`, `robots.txt`, `llms.txt` e um feed de produtos legível por máquina.
- [x] Configuração da loja para permitir ou bloquear crawlers de IA.

Frontends hospedados externamente cuidam do próprio SEO pela API pública.

## Fase 5 · Privacidade (LGPD e GDPR) (concluída) {#phase-5-·-privacy-lgpd-and-gdpr-done}

- [x] Aviso de cookies na storefront padrão e no exemplo, com aceitar, rejeitar e preferências.
  Os scripts de analytics só carregam após o consentimento, e o consentimento é registrado.
- [x] Páginas de política de privacidade e termos editáveis no Admin.
- [x] Os clientes podem baixar seus dados e excluir a conta. Os pedidos são anonimizados, não
  excluídos, por causa das obrigações de guarda de registros fiscais.

## Fase 6 · Pós-venda e integrações {#phase-6-·-after-sales-and-integrations}

| Core | Plugin |
| :--- | :--- |
| Remessa no pedido: transportadora, código de rastreio, link e status, editáveis à mão | Etiquetas e atualizações de rastreio (transportadora) |
| Solicitação de devolução, motivo, aprovação e reposição no estoque | Logística reversa (transportadora) |
| Registro de reembolso | Reembolso em dinheiro (gateway de pagamento) |

- [x] Tipo de plugin `integration`: recebe eventos de domínio, devolve um conjunto limitado de ações validadas
  pelo core, aceita webhooks de entrada e executa tarefas agendadas.
- [x] Remessas, devoluções e reembolsos.
- [x] O cliente confirma o recebimento: um pedido enviado passa a entregue pela página do pedido
  (`POST /api/v1/storefront/orders/{id}/received`), o que abre o prazo de devolução.
- [x] Status de pedido `returned`: definido pelo core quando as devoluções recebidas cobrem todas as unidades do pedido,
  então o status diz que as mercadorias voltaram para a loja. Ele não depende de reembolsos, que podem ser parciais.
- [x] O cliente cancela um pedido pago pela página do pedido até ele entrar em preparação: as unidades voltam
  ao estoque e o pagamento é reembolsado. A partir da preparação, o cliente pede à loja, pela
  conversa do pedido.
- [x] Cancelar um pedido pago pelo Admin, antes da preparação, o reembolsa pelo plugin de pagamento
  (`refund: false` em `PATCH /api/v1/admin/orders/{id}/status` ou na ferramenta MCP `update_order_status`
  pula essa etapa). O cancelamento vale mesmo que o gateway falhe; o registro de reembolso mostra a falha.
- [x] Nota fiscal por um ERP: configuração opcional para exigir CPF/CNPJ no checkout, a permissão
  `invoice_data` e a ação `record_invoice` para plugins `integration`, a nota no pedido no Admin, na
  página do cliente, na API e no MCP, e um e-mail quando é autorizada. O core nunca emite notas.

## Fase 7 · Storefront padrão completa {#phase-7-·-complete-default-storefront}

- [x] Mega menu, história, FAQ, páginas de devoluções, entrega e contato, favoritos, produtos vistos
  recentemente e uma página 404.
- [x] Os temas declaram as próprias páginas no `theme.json`, com metadados e entradas no sitemap.

## Fase 8 · Administração com IA em primeiro lugar (concluída) {#phase-8-·-ai-first-administration-done}

O dono da loja gerencia a loja conversando com uma IA conectada pelo MCP.

- [x] Importação de catálogo de qualquer planilha: a IA lê o arquivo onde ele está, mapeia as colunas e
  envia as linhas. O core as confere, mostra o que seria criado, atualizado ou recusado e aplica
  somente o que foi confirmado. Repetir uma importação não duplica produtos.
- [x] Atualização em massa de preços e estoque com a mesma prévia e confirmação.
- [x] Verificação da saúde do catálogo para a IA: imagens, descrições, GTIN ou NCM ausentes e preços estranhos.

## Fase 9 · Equipe e desenvolvedores (concluída) {#phase-9-·-team-and-developers-done}

- [x] Vários usuários do Admin com papéis.
- [x] Referência OpenAPI e um guia para o dono da loja.

## Fase 10 · Dados e capacidades dos plugins {#phase-10-·-plugin-data-and-capabilities}

Os plugins ficam no sandbox e nunca tocam o banco de dados. Eles recebem um pequeno conjunto de capacidades que
o core executa por eles, e o dono da loja aprova cada uma ao instalar ou atualizar.

- [x] Capacidade `storage` no manifesto, para plugins `integration`. O dono da loja a aprova
  na instalação; uma atualização que a adiciona exige uma nova aprovação.
- [x] Capacidade `read` no manifesto, aprovada pelo dono da loja (`carts` primeiro).
- [ ] Capacidade `actions`, com a mesma revisão.
- [x] Armazenamento isolado de plugins (`plugin_data`) pelas funções do host `store_get`, `store_set`,
  `store_delete` e `store_list`, com cota, limites de tamanho, limite de chamadas por execução e uma entrada no
  Audit Log para cada execução que grava. O core define o id do plugin; um plugin não consegue ler os dados de outro
  plugin. Exemplo: `oxid-store-plugin-storage-demo`.
- [x] Acesso de leitura por uma função do host, não por SQL: `read_carts` devolve carrinhos abandonados, somente para
  clientes que aceitaram receber marketing na conta.
- [x] Opt-in de marketing na conta do cliente (cadastro, checkout e página da conta, com data e
  origem, desligado por padrão), usado pelo `read_carts` no lugar da escolha de cookies. Necessário antes de qualquer
  plugin enviar mensagens de marketing por conta própria.
- [x] Acesso de leitura a pedidos e produtos: `read_orders` e `read_products`, com páginas, sem dados
  pessoais nem custo, uma aprovação por tipo.
- [x] Painéis do Admin vindos de plugins, primeiro slot `customer.detail`: um plugin declara o slot e
  descreve o painel como blocos JSON (`text`, `notice`, `stats`, `table`). O Admin o desenha como uma aba
  da tela do cliente com componentes fixos, então um plugin nunca entrega código de interface.
- [ ] Mais slots no Admin (`order.detail`, `product.detail` e uma página própria), botões que chamam
  o plugin e regras escritas sobre onde e como um plugin pode adicionar coisas ao Admin.
- [x] Atualizações seguras de plugins: `data_version` e `migrate(from, to)` com uma cópia dos dados antes, rollback
  automático de dados e arquivos se falhar, e uma confirmação ao voltar para um formato de dados mais antigo.
- [x] Uma chamada de teste da nova versão antes de ela substituir a que está em execução (o export opcional `self_test`).
- [x] Tela de aprovação que lista `storage`, `read`, dados de pedidos e painéis do Admin em linguagem simples,
  marca o que é novo em uma atualização e avisa quando um plugin lê dados de clientes e pode contatar um
  host externo. Mais um guia para autores (peça o mínimo, amplie primeiro, remova depois).
- [x] Plugin de exemplo `abandoned-carts` (`oxid-store-plugin-abandoned-carts`): encontra carrinhos parados, mantém uma
  fila de trabalho, deixa um CRM puxá-la e a limpa quando o cliente é excluído. O envio a um CRM por conta
  própria espera o log de requisições de saída abaixo.
- [x] Dados saindo da loja: requisições de saída registradas por destino e tamanho, e uma regra de que um
  plugin com `read` só pode alcançar hosts aprovados pelo dono. Um registro de plugins revisado e assinado
  vem depois, como uma camada extra e não como a única defesa.

## Fase 11 · Produtos digitais {#phase-11-·-digital-products}

Venda arquivos e acessos sem envio: e-books, cursos, software, templates e chaves de licença.

- [x] Tipo de produto `digital`: sem etapa de frete, sem endereço obrigatório no checkout, estoque ilimitado.
- [x] Armazenamento privado de arquivos para os arquivos do produto, em `storage/private/`. Eles nunca ficam sob
  a pasta pública `/media`. Arquivos grandes em um plugin `storage` (S3, R2, MinIO) ficam para depois.
- [x] Entrega após o pagamento: o comprador recebe links de download assinados, que expiram após 7 dias
  e têm um limite de downloads (`DOWNLOAD_MAX`, 5 por padrão). Os links aparecem na página do pedido e no
  e-mail do pedido (o e-mail precisa de `PUBLIC_URL`).
- [x] Novo download pela conta do cliente: a página do pedido mostra os downloads restantes e emite
  novos links.
- [x] Chave de licença opcional por venda: gerada pelo core ou tirada de uma lista que o dono envia.
- [x] Reembolsos e pedidos cancelados revogam o acesso. O acesso é verificado a cada download.
- [x] Carrinhos mistos: o frete se aplica apenas aos itens físicos.
- [x] Admin e MCP: enviar e anexar arquivos, devolver downloads, encerrar ou reabrir o acesso.
  O Admin também pode reenviar os links por e-mail. Ainda em aberto: definir a expiração por produto.
- [x] Eventos de domínio `download.granted` e `download.revoked` para webhooks e plugins.
- [x] Limites contra abuso nos downloads (30 por minuto por endereço). Excluir a conta de um
  cliente encerra os links dos pedidos dele. Ainda em aberto: um plugin `storage` para os arquivos do produto.

## Fase 12 · Assinaturas {#phase-12-·-subscriptions}

O core gerencia a assinatura. Um plugin de pagamento apenas cobra e informa o resultado. O core
nunca guarda dados de cartão.

| Core | Plugin |
| :--- | :--- |
| Planos, assinaturas e o estado delas (ativa, em atraso, pausada, cancelada) | A cobrança recorrente no gateway (token de cartão, Pix recorrente) |
| Data da próxima renovação e um pedido por ciclo de cobrança | Resultado de cada cobrança, devolvido como webhook |
| Agenda de novas tentativas após uma cobrança falhar, depois suspensão | Regras de nova tentativa específicas do gateway |
| Acesso aos produtos digitais enquanto a assinatura está ativa | |

- [x] Planos: preço e período de cobrança (semana, mês, ano), para produtos digitais. O preço do plano
  é copiado para cada assinatura, então uma mudança de preço afeta apenas novos assinantes.
- [ ] Período de teste e planos que dão acesso a vários produtos.
- [x] Ciclo de vida da assinatura: início (o primeiro pagamento a ativa), renovação, pausa, retomada, cancelamento ao
  fim do período ou agora. Ainda em aberto: trocar de plano.
- [x] A renovação cria um pedido a cada ciclo, três dias antes do fim do período, então relatórios, reembolsos
  e pós-venda continuam funcionando. O cliente o paga pela página do pedido e recebe o e-mail
  habitual de novo pedido.
- [x] Cobranças que falham: uma renovação não paga deixa a assinatura em atraso quando o período termina, e
  ela é cancelada após 7 dias. O cliente recebe um e-mail a cada etapa, e o acesso aos produtos
  digitais é encerrado junto com a assinatura. Ainda em aberto: novas tentativas automáticas (elas dependem do plugin).
- [x] Conta do cliente: ver a próxima cobrança, pausar, retomar e cancelar. Ainda em aberto: trocar a
  forma de pagamento.
- [x] Admin e MCP: planos, listar e filtrar assinaturas, pausar, retomar e cancelar. Ainda em aberto:
  trocar de plano e ver as renovações de uma assinatura.
- [x] Cobranças recorrentes: `create_payment` com um token de cartão salvo (`save_card`, `card_token`); o
  webhook de pagamento habitual as confirma.
- [x] Eventos de domínio `subscription.created`, `subscription.renewed`, `subscription.past_due` e
  `subscription.canceled`.
- [x] As mudanças de preço valem para novos assinantes, e os existentes mantêm o preço deles.
- [x] E-mail de aviso antes de uma renovação.

## Fase 13 · Plugins de e-mail {#phase-13-·-e-mail-plugins}

O core já envia e-mail por SMTP e aceita plugins `email` para APIs de fornecedores. Esta fase adiciona
os dois primeiros oficiais, cada um em seu próprio repositório.

- [x] Plugin [`oxid-store/oxid-store-plugin-ses`](https://github.com/oxid-store/oxid-store-plugin-ses)
  para o Amazon SES: região e chave de acesso como configurações, a chave secreta guardada criptografada e
  `email.*.amazonaws.com` como único host permitido. As requisições são assinadas com a Signature Version 4,
  conferida contra o vetor de teste da AWS. O core agora passa `amz_date` e `date_stamp` para
  `send_email`, porque um plugin não tem relógio.
- [x] Plugin [`oxid-store/oxid-store-plugin-resend`](https://github.com/oxid-store/oxid-store-plugin-resend)
  para o Resend: chave de API como configuração secreta e `api.resend.com` como único host permitido.
- [x] Ambos enviam o e-mail transacional da loja (pedido, conta e recuperação de senha) pelo contrato
  `send_email` existente, com o endereço e o nome do remetente tirados das configurações da loja.
- [x] Um envio que falha é informado ao Admin com um motivo claro (chave recusada, mensagem rejeitada,
  limite de requisições, indisponibilidade), e o plugin nunca registra a mensagem em log nem a repete em um erro.
- [ ] Testar com o sandbox ou o modo de teste de cada provedor. Feito até agora, contra as APIs reais com chaves
  falsas: chave errada e configurações ausentes. Ainda em aberto: endereço entregue e rejeitado (eles exigem uma conta
  verificada) e uma indisponibilidade do provedor.

## Fase 13b · Templates de e-mail e identidade visual {#phase-13b-·-e-mail-templates-and-branding}

Os e-mails que a loja envia hoje são texto simples com redação fixa. O dono deveria poder
deixá-los com a cara da loja, sem uma ferramenta de marketing.

- [x] Identidade visual: um logo e uma cor da marca nas configurações da loja, usados em um layout HTML padrão.
- [x] Uma área "E-mails" no Admin para editar o assunto e o texto de cada mensagem transacional
  (pedido recebido, pago, enviado, entregue, cancelado, código de login, redefinição de senha, downloads e
  avisos de assinatura), com variáveis como `{order}` e `{total}`, uma prévia, um botão para voltar à
  redação padrão e um envio de teste.
- [x] Os plugins de e-mail ganham um campo `html` ao lado de `text`, e o SMTP envia os dois. Plugins que ignoram
  `html` continuam funcionando com o texto.
- [ ] Não incluído: campanhas e newsletters. Um CRM ou uma ferramenta de marketing faz isso, como um
  plugin de integração, e ele precisa antes do opt-in de marketing da Fase 10.

## Fase 13c · E-mails vindos do tema da storefront {#phase-13c-·-e-mails-from-the-storefront-theme}

O tema da storefront pode carregar os e-mails da loja, de modo que a mesma pessoa que cria o visual da
loja cria o visual dos e-mails. A redação própria da loja continua como fallback.

- [x] Uma pasta `emails/` no tema: `emails/<key>.html`, com o nome da chave da mensagem
  (`order.paid`, `password_reset` e assim por diante). Um `emails/_layout.html` opcional guarda o cabeçalho,
  o rodapé, `{logo}` e `{color}`. O core apenas substitui as `{variables}`: nenhum código ou lógica é executado em um
  template, e os valores são escapados. O nome do arquivo precisa ser uma chave conhecida, então nada fora da
  pasta pode ser lido. Um exemplo pronto faz parte da storefront de exemplo, escrito com CSS inline
  e tabelas para funcionar nos clientes de e-mail.
- [x] Qual redação vence, para cada mensagem: o arquivo do tema; senão o texto editado no Admin; senão
  o texto embutido. A parte em texto simples também é sempre enviada.
- [x] O Admin mostra de onde vem cada mensagem (tema, editada aqui, embutida). Quando ela vem
  do tema, uma nota informa o arquivo, e a prévia e o envio de exemplo o usam. O assunto
  e o texto simples ainda vêm do Admin ou da redação embutida.
- [x] Ligar ou desligar cada mensagem. Uma loja que envia os próprios e-mails a partir de um CRM pelos webhooks
  de pedidos mandaria ao cliente o mesmo aviso duas vezes. Uma mensagem desligada não é
  enviada nem colocada na fila. O código de login e a redefinição de senha não podem ser desligados. A chave geral de
  "e-mails de pedidos" continua funcionando, e cada alteração é gravada no log de auditoria.

## Fase 14 · Chat com IA no Admin {#phase-14-·-ai-chat-in-the-admin}

O dono da loja conversa com uma IA dentro do Admin, com a própria conta no provedor de IA. O
chat usa as mesmas ferramentas do servidor MCP, então pode fazer o que um cliente MCP faz, sob os mesmos
escopos e a mesma auditoria.

| Core | Plugin |
| :--- | :--- |
| Tela de chat, histórico de conversas, execução de ferramentas e cartões de confirmação | Um plugin `ai` por provedor: Claude, OpenAI, Gemini ou qualquer servidor compatível com OpenAI (inclusive modelos locais) |
| Escopos, limites de requisições, teto de gastos e o Audit Log | A chamada à API do provedor |

- [x] Tela de chat no Admin, mostrando cada chamada de ferramenta. Só o dono da loja pode usá-la, e a
  conversa fica na aba do navegador. Ainda em aberto: transmitir a resposta em streaming e guardar o histórico na
  loja.
- [x] Tipo de plugin `ai`: o contrato entre o core e um provedor (mensagens e chamadas de ferramentas na entrada,
  resposta e chamadas de ferramentas na saída). Os provedores são plugins, de acordo com a regra do produto acima.
- [x] A chave de API do próprio dono, guardada criptografada como os outros segredos de plugins e nunca devolvida ao
  navegador. O core faz a requisição, não o navegador.
- [x] As mesmas ferramentas do MCP. Toda ação que altera algo mostra um cartão de confirmação com o que
  vai acontecer e só roda depois que o dono aceita. Ferramentas que carregam segredos ou exportam
  dados pessoais não são oferecidas.
- [ ] Cada papel da equipe vê apenas as ferramentas que o seu papel permite (hoje o chat é só para o dono).
  Feito: o Audit Log registra o chat de IA como o ator, com o membro da equipe que pediu.
- [ ] Um teto mensal de gastos. Feito: 20 mensagens por minuto e no máximo 8 passos por mensagem.
- [x] Privacidade: a tela diz que os dados vão para o provedor, e os dados pessoais (e-mail,
  documento, telefone, endereço) ficam ocultos nos resultados das ferramentas, a menos que o dono desligue isso. Texto
  que os clientes digitaram livremente ainda pode conter dados pessoais.

## Fase 15 · Plugin de pagamento Asaas {#phase-15-·-asaas-payment-plugin}

A primeira loja a entrar no ar é a do próprio dono, e ela cobra pelo Asaas. Este plugin é o
primeiro gateway de pagamento real e prova o contrato `payment` em produção. Ele vive em seu próprio
repositório, `oxid-store/oxid-store-plugin-asaas`.

- [x] Core: o contrato de pagamento carrega o pagador. Um plugin de pagamento declara `payment_methods`
  (`pix`, `boleto`, `credit_card`) e `requires_document`; o checkout coleta o método, o
  nome e o CPF ou CNPJ (conferido pelos dígitos) e os envia, com a data de hoje, para
  `create_payment`. Eles são guardados no pedido e apagados junto com a conta do cliente.
- [x] Telas de checkout (a storefront de exemplo e a que acompanha o core): a escolha da forma de
  pagamento, o campo de CPF ou CNPJ e os payloads do QR code Pix, do boleto e do link de cartão.
- [x] Plugin do tipo `payment` para o Asaas (v0.1.0, escrito e conferido contra a API de sandbox com uma chave
  falsa; ainda não executado com uma chave real de sandbox): Pix, boleto e cartão de crédito, criados a partir do checkout
  com o nome e o CPF ou CNPJ do cliente.
- [x] Webhook do Asaas: o plugin confere o token de acesso que o Asaas envia, e o core marca o pedido como
  pago, vencido ou reembolsado. Notificações repetidas não alteram um pedido duas vezes.
- [x] Configurações no Admin: chave de API (secreta), sandbox ou produção e o token do webhook.
- [x] Os reembolsos pela tela do pedido passam pelo plugin (`refund_payment`; o boleto ainda não pode ser
  reembolsado por este plugin: o Asaas usa outra rota para isso, que é assíncrona).
- [x] Cobranças recorrentes para assinaturas com o cartão salvo (plugin 0.4.0).
- [ ] Testar uma assinatura e sua renovação no sandbox do Asaas e pedir ao Asaas para habilitar a tokenização em
  produção.
- [x] Testar o fluxo completo no sandbox do Asaas: Pix pago, boleto pago, cartão recusado, webhook enviado
  duas vezes e um reembolso.

Concluída quando: a loja do dono recebe um pedido real pelo Asaas.

## Fase 15b · Formulário de cartão dentro da loja {#phase-15b-·-card-form-inside-the-store}

Pagar com cartão sem sair da loja importa para a conversão e a confiança. Os gateways diferem: o Mercado
Pago oferece um formulário embutido que envia o cartão direto do navegador para o gateway (a loja
apenas repassa um token); o Asaas só recebe o cartão pela API, então o cartão passa pelo servidor da loja
uma vez. O plugin pode oferecer os dois modos e o dono escolhe.

- [x] Contrato: um plugin de pagamento declara `card_form` (opcionalmente atrelado a uma de suas configurações). Com
  ele ligado, `create_payment` recebe o cartão, o `remote_ip` e o endereço do pagador. O core confere o
  cartão, o recusa para um plugin sem o formulário e nunca o guarda nem o registra em log.
- [x] Checkout e página do pedido da storefront que acompanha o core: campos do cartão e uma nova
  tentativa no mesmo pedido quando o cartão é recusado.
- [x] O mesmo na storefront de exemplo.
- [x] Plugin do Asaas 0.3.0: a configuração "formulário próprio ou página do Asaas" (página por padrão) e a cobrança com
  o cartão.
- [x] Plugin do Asaas 0.4.0: guarda o `creditCardToken` para cobranças recorrentes.
- [ ] Testar cartões recusados e aprovados no sandbox do Asaas.
- [x] Um contrato de hosted-fields (token no lugar do cartão) e o plugin do Mercado Pago, o primeiro a usá-lo.
- [ ] Testar o plugin do Mercado Pago com credenciais de teste.
- [ ] Cartões salvos para compras com um clique.

## Fase 16 · Várias instâncias {#phase-16-·-several-instances}

- [ ] Executar mais de uma instância do core atrás de um balanceador de carga: arquivos de plugins em armazenamento compartilhado, a
  fila de jobs e o cache no Valkey, e workers em segundo plano que não executam duas vezes.
- [ ] Teste de carga no checkout e na reserva de estoque, e publicar os números.
- [ ] Testar com várias instâncias do OxidStore no mesmo servidor, e uma forma de instâncias na mesma
  rede descobrirem que as outras existem.

## Fase 17 · Dashboard {#phase-17-·-dashboard}

- [x] Alertas, vendas por período com comparação e estoque a repor.
- [x] Margem por produto, quando os custos estiverem preenchidos.
- [x] Um aviso fora do Admin (resumo por e-mail) para o que é urgente.

## Depois {#later}

- [ ] Biblioteca de mídia melhor: pastas, etiquetas, mover ou excluir vários arquivos de uma vez,
  filtros por tipo e data, e ver onde cada arquivo é usado. Hoje só há busca pelo nome. Também pelo MCP.
- [ ] Google Drive e outros plugins de integração.
- [x] Google Merchant Center: nativo, em Admin → Plugins, desligado até o dono ligá-lo.
- [x] Árvore de categorias com imagens.
- [x] Exportação CSV de pedidos, clientes e produtos.
- [ ] Impostos.
- [ ] Template oficial de storefront renderizada no servidor.
- [ ] Página pública na wiki: como obter as chaves do Google e definir a redirect URI, com capturas de tela (também
  cobre as outras chaves: pagamentos, e-mail, frete).

## Ideias · sem prioridade {#ideas-·-no-priority}

Anotadas para não se perderem. Nenhuma delas tem data.

- [x] Harness de desenvolvimento: um comando sobe uma loja descartável (banco de dados próprio, porta própria, plugins falsos de pagamento e frete) e executa cenários para a regra de "nenhum plugin instalado", cupons, prévia de rascunho e isolamento de clientes. Ainda não ligado aos workflows do GitHub.
- [x] Avaliações de produtos: só quem comprou pode avaliar, o dono modera no Admin e pelo MCP,
  e as estrelas chegam à página do produto e aos dados para mecanismos de busca. A API entrega `avg_rating`,
  `review_count` e os dados para `aggregateRating`; o tema de exemplo ainda precisa exibi-los.
- [ ] Avaliações: avisar o dono quando uma avaliação estiver esperando (uma linha no resumo diário de
  alertas) e deixar um cliente votar que uma avaliação foi útil.
- [ ] Backup de dentro da ferramenta: o dono escolhe um destino (uma pasta no disco ou S3 e
  serviços compatíveis como R2 e MinIO) e a loja grava o backup lá. Ele cobre o
  banco de dados e a pasta `storage/`, criptografados antes de sair, com uma restauração testada.
  O desenho ainda está em aberto (dump do banco dentro da imagem ou em Rust, agendamento e retenção,
  S3 como plugin de storage, fluxo de restauração). Até lá, faça backup do banco de dados e de `storage/` à mão.
- [ ] Prévia de rascunho para páginas além dos produtos (categorias, páginas institucionais).
- [ ] Storefront de teste em endereço próprio: servir um segundo build da storefront (por exemplo, uma nova
  home) a partir do core sob um link assinado, mantido fora dos mecanismos de busca.
- [ ] Tags exibidas e filtráveis na storefront.
- [ ] Limites contra abuso nas rotas públicas que ainda não têm nenhum (criar carrinho, checkout, pagamento,
  taxas de frete, consulta de CEP, mensagens de pedidos, inscrição), com os valores definidos por variáveis de
  ambiente; um limite mais apertado no pagamento contra teste de cartões.
- [ ] Prova de trabalho (proof of work) opcional (sem cookie, sem serviço externo) para cadastro, códigos por e-mail e
  checkout, ligada no Admin; Cloudflare Turnstile como alternativa.
- [ ] Loja pronta para agentes de compra. Nível 1: um MCP público para o comprador (busca, produto,
  sacola, frete, cupom), somente leitura. Nível 2: o agente cria o pedido e devolve o link de
  pagamento para a pessoa pagar. Nível 3: pagamento delegado com limites e aprovação, depois de estudar
  os protocolos abertos. Os agentes recebem chave e limites próprios em vez da barreira para visitantes.
- [ ] Combos (bundles): vender vários produtos como uma única oferta, com preço próprio ou um desconto, e
  estoque que é descontado dos produtos que a compõem. Aparece no carrinho como uma linha que lista o que ela
  contém; reembolsos e devoluções funcionam por item.
- [ ] Reservas (bookings), para ingressos e horários marcados (consultas, aulas, eventos): um produto que tem
  datas e horários, com um número limitado de vagas por horário, a vaga segurada enquanto o cliente
  paga (como na reserva de estoque) e liberada se o pagamento não chegar. Após o pagamento, o
  cliente recebe uma confirmação com a data e um link para alterar ou cancelar dentro das regras do dono.
  Os ingressos podem ter um código que o dono confere na porta. Precisa de um plano para lojas que não têm
  plugin de pagamento (uma reserva pode ser "solicitar um horário", pago depois).
- [ ] Harness, próximos passos nesta ordem: saída curta (uma linha por cenário) e um guia curto para
  agentes; executar o harness nos checks do GitHub; um cenário de migração (versão antiga para a nova, com dados);
  cenários de limites contra abuso; um servidor Asaas falso para que o plugin real do Asaas possa ser testado sem
  uma conta; um modo que sobe a imagem publicada para que autores de plugins e temas precisem apenas do Docker;
  teste no navegador do tema de exemplo.

## Por último · E-mails de pedido mais ricos {#last-·-richer-order-e-mails}

Os e-mails de pedido são curtos: o dono achou o e-mail de compra seco. A fazer quando o dono montar
a loja real, ajustando estes pontos conforme surgirem.

- [x] Listar os produtos do pedido (nome, variação, quantidade, preço) e os totais, o endereço de
  entrega e a forma de pagamento, como variáveis que o texto e o tema podem usar (por exemplo, `{items}`).
- [x] Imagem do produto ao lado de cada linha na versão HTML.
- [x] Um link para a página do pedido.
- [x] Os e-mails da storefront de exemplo atualizados para usar tudo isso.
