# Guia do dono da loja {#store-owner-guide}

Uso do dia a dia de uma loja OxidStore. Para instalar, siga o
[Guia de deploy](./DEPLOY_GUIDE.md). Tudo o que está abaixo acontece no Admin, em `/admin`.

## Primeiro dia {#first-day}

1. **Entre.** O Admin pode pedir um código enviado por e-mail em um dispositivo novo.
2. **Segurança e e-mail:** configure o SMTP e envie um teste. Os códigos de acesso, os links de
   redefinição de senha e as atualizações de pedido dependem disso.
3. **Config:** nome da loja, moeda, idioma, CEP de origem do frete e scripts de analytics. A
   tela tem abas (Loja, Checkout e pagamentos, Frete, Avisos, Aparência e conta,
   Sistema); a barra **Salvar dados da loja** fica no rodapé das quatro primeiras.
4. **Privacidade:** revise a política de privacidade e os termos. Os textos padrão são um ponto de
   partida, não aconselhamento jurídico.
5. **Plugins:** instale o que você precisa para pagamento e frete, preencha as configurações e
   ative. Leia o que cada plugin pede para acessar antes de ativá-lo.
6. **Vitrine:** mantenha o tema que já vem incluso ou envie o seu.
7. Faça um pedido de teste do começo ao fim antes de divulgar a loja.

## Catálogo {#catalog}

- Um **produto** tem uma ou mais **variantes**. Preço e estoque pertencem à variante, identificada
  pelo SKU.
- Só produtos **ativos** aparecem na loja. Os rascunhos ficam só para você revisar.
- As **Coleções** são as categorias da loja: agrupam produtos para menus e para a página inicial. Coloque uma dentro de outra (até três níveis) e dê uma imagem a ela; a página da categoria mostra também o que está nas subcategorias. A **Mídia** guarda suas imagens.
- Preencha imagens, descrição, peso e dimensões (as cotações de frete usam esses dados), e NCM e GTIN
  se suas notas fiscais precisarem.

### Produtos afiliados {#affiliate-products}

Em **Produtos**, escolha **Afiliado (marketplace)** ao criar ou editar um produto. Cole o link
completo gerado pelo marketplace, incluindo os parâmetros de rastreamento. No editor, adicione a
descrição em **Geral & SEO** e as fotos em **Fotos / Galeria**. Defina o status como **Ativo** para
publicar. O marketplace cuida da compra, do pagamento, do frete e da comissão. O produto afiliado
dispensa SKU, preço, estoque e plugin de pagamento.

### A partir de uma planilha {#from-a-spreadsheet}

Conecte uma IA em **IA / MCP** e peça para ela importar seu arquivo. Ela mostra uma prévia, você confirma
e os produtos novos chegam como rascunho. **Importações** lista cada execução e permite desfazê-la. Veja
[Importando planilhas](./AI_MCP_GUIDE.md#importing-spreadsheets).

### Preço sob consulta {#price-on-request}

Marque **Preço sob consulta** no formulário do produto para esconder o preço. O produto não pode ser comprado
online; o botão leva o cliente ao **Link para pedir preços**, em **Config**. Ele pode ser:

- WhatsApp: `https://wa.me/5511999999999` (código do país e DDD, só dígitos).
- E-mail: `mailto:loja@exemplo.com.br`. A mensagem já abre com o nome e o link do produto preenchidos.
- Sua página de chat ou de contato: `https://your-store.com/contact`.

O link aceita `https://`, `http://`, `mailto:` e `tel:`, com até 500 caracteres. A loja
troca `{product}` pelo nome do produto, `{url}` pelo endereço da página do produto e `{slug}` pelo
identificador dele, por exemplo `https://your-store.com/contact?item={product}`. Links web abrem em uma
nova aba. Lojas que já tinham um número de WhatsApp continuam funcionando: ele virou um link `https://wa.me/...`.

### Cupons para parte da loja {#coupons-for-part-of-the-store}

Em **Cupons**, escolha **Vale para**: a loja toda, produtos específicos, produtos com uma tag ou
categorias. Por exemplo, 20% de desconto em tudo com a tag `retro`, ou R$ 10 de desconto na categoria
Super Nintendo. Só os itens correspondentes na sacola recebem desconto, e o pedido mínimo conta só esses
itens. Se nada na sacola corresponder, o cliente vê que o cupom não se aplica. Produtos com
preço sob consulta ou vendidos só por assinatura nunca recebem desconto. Os cupons que você já tem continuam
valendo para a loja toda.

### Primeira compra e usos por cliente {#first-purchase-and-uses-per-customer}

Em **Cupons**, ative **Somente primeira compra** para um cupom de boas-vindas: ele funciona para um cliente que ainda não tem pedido pago. **Usos por cliente** limita quantos pedidos do mesmo cliente podem usar um cupom (vazio significa sem limite). Pedidos cancelados não contam. Clientes logados são reconhecidos pela conta; os demais, pelo e-mail digitado no checkout. O cupom é verificado quando o pedido é feito, então o carrinho o aceita e um cliente que não se qualifica vê uma mensagem clara no checkout. As pessoas podem usar vários endereços de e-mail, então isso reduz o abuso, mas não impede quem está determinado.

### Links de cupom {#coupon-links}

Adicione `?cupom=CODE` a qualquer endereço da loja, por exemplo `https://your-store.com/?cupom=WELCOME10`. O
cupom é aplicado quando o cliente adiciona um produto. Se houver pedido mínimo, ele espera até o carrinho
atingi-lo.

## Pedidos {#orders}

1. Um pedido novo aguarda pagamento. Os plugins de pagamento o confirmam; caso contrário, mude o status você mesmo.
2. Embale e adicione um **envio** com transportadora e código de rastreio. O cliente o vê na
   conta dele.
3. Responda às dúvidas em **Mensagens**.

### Notas fiscais (NF-e) {#invoices}

A loja não emite notas: quem emite é o seu ERP. Para conectar um, instale o plugin dele e aprove o
acesso aos dados de nota fiscal, que incluem o CPF ou CNPJ do cliente, e ligue **Configurações →
Checkout → Pedir CPF/CNPJ em todo checkout**. Cite o ERP na política de privacidade. A nota aparece
no pedido no Admin e na página do pedido do cliente, que recebe um e-mail quando ela é autorizada.
Você também pode registrar ou corrigir uma nota à mão no pedido. Quando o cliente apaga a conta, os
links do DANFE e do XML são removidos; número e chave ficam como registro fiscal.

### Avaliações {#reviews}

Abra **Avaliações** e ative **Aceitar avaliações de clientes** (começa desligado). Só um cliente logado
que recebeu o produto (digital: basta estar pago) pode avaliá-lo, uma vez, com 1 a 5 estrelas, um texto e até 3 fotos. Nada
aparece na loja até você aprovar. O menu mostra quantas estão esperando.

- **Aprovar** exibe na página do produto; **Rejeitar** esconde; **Excluir** remove a avaliação e as fotos dela.
- **Responder** escreve uma resposta pública abaixo da avaliação (visível depois de aprovada).
- Quando um cliente edita uma avaliação, ela volta para **Pendente**.
- Excluir ou anonimizar um cliente também exclui as avaliações e fotos dele.
- Desligar a configuração esconde todas as avaliações e impede novas. Suas avaliações aprovadas continuam salvas.
- A storefront incluída mostra as estrelas nos cards e nas páginas de produto, a lista de avaliações com fotos e a sua resposta, e o formulário de avaliação para clientes que compraram o produto. Nada disso aparece enquanto a configuração estiver desligada.
- O texto e as fotos dos clientes não são confiáveis. Olhe as fotos antes de aprovar.

### Devoluções e reembolsos {#returns-and-refunds}

O cliente pede a devolução pela página do pedido, ou você abre uma. Aprove ou rejeite, marque como
recebida e escolha se os itens voltam ao estoque. Depois registre o **reembolso**: `manual` quando
você mesmo envia o dinheiro, `gateway` quando o plugin de pagamento permite. Só administradores fazem reembolso.

## Clientes e privacidade {#customers-and-privacy}

Os clientes podem baixar seus dados e excluir a própria conta por conta própria. Os administradores podem fazer as duas coisas
por eles na página do cliente. A exclusão anonimiza os pedidos e os mantém para os registros fiscais. Não pode ser
desfeita.

## Login com Google {#sign-in-with-google}

No Admin, abra **Login social** para deixar os clientes entrarem com a conta Google. Crie um
"ID do cliente OAuth" (tipo Aplicativo da Web) no Google Cloud Console, cole aqui o Client ID e o
Client Secret, copie para o console do Google o URI de redirecionamento mostrado na página e ative.
O secret é salvo criptografado e nunca é mostrado de novo. Enquanto não estiver ativo e completo, nenhum botão do Google
aparece e os clientes continuam entrando como antes. A storefront incluída mostra o botão sozinha; um tema próprio precisa mostrá-lo também, veja
o guia da storefront. Se o e-mail do Google pertencer a um cliente que já tem conta, as
duas são unificadas, mas só quando o Google confirma esse e-mail.

## Sua equipe {#your-team}

**Equipe** adiciona pessoas com e-mail e senha próprios. Não compartilhe uma conta.

| | Administrador | Operador |
| :--- | :--- | :--- |
| Catálogo, mídia, coleções, cupons | Sim | Sim |
| Pedidos, envios, devoluções, mensagens, clientes | Sim | Sim |
| Prévia de importações | Sim | Sim |
| Aplicar ou desfazer importações, reembolsos, exportação e exclusão de dados de clientes | Sim | Não |
| Plugins, tema, configurações da loja, páginas legais, e-mail, atualizações | Sim | Não |
| Tokens de IA, webhooks, log de auditoria, equipe | Sim | Não |

Os operadores ainda podem ver algumas dessas áreas pela API, mas não podem alterá-las. Dê à nova pessoa uma
senha inicial e peça que ela a troque em **Segurança e e-mail → Minha senha**. Bloquear
alguém ou mudar o papel ou a senha dessa pessoa a desconecta na hora.

Os tokens de IA não ficam presos à pessoa que os criou. Revise a lista em **IA / MCP** quando
alguém sair.

## Trabalhando com uma IA {#working-with-an-ai}

Crie um token por assistente, só com os escopos de que ele precisa, e revogue o que não usar mais.
Pedidos úteis:

- *"Confira meu catálogo e diga o que está faltando."*
- *"Aumente em 5% o preço de todas as canecas. Mostre a prévia antes."*
- *"Quais pedidos estão pagos e não foram enviados?"*
- *"Escreva rascunhos de resposta para as mensagens de clientes em aberto. Não envie antes de eu ler."*

O **Log de auditoria** mostra o que cada token alterou.

## Backups e atualizações {#backups-and-updates}

Faça backup do banco de dados, da pasta de storage e do `.env`, e teste uma restauração. Leia o changelog antes de
atualizar. Os comandos estão em [Atualizações e backups](./DEPLOY_GUIDE.md#_6-updating-backups).

## Quando algo dá errado {#when-something-goes-wrong}

| Problema | O que fazer |
| :--- | :--- |
| Nenhum código de acesso chega | Gere um no servidor: veja [Quando o e-mail está fora do ar](./DEPLOY_GUIDE.md#when-e-mail-is-down). |
| Esqueceu a senha | Use **Esqueci minha senha** na página de login. |
| Uma integração parou | Abra a página do plugin e leia os jobs recentes. |
| Um produto não aparece na loja | Confira se ele está ativo, e não como rascunho. |
