//! Metadados para buscadores e motores de resposta. O tema continua estático: o core escreve
//! título, descrição, Open Graph, dados estruturados e o texto da página no `index.html` servido,
//! e gera `robots.txt`, `sitemap.xml`, `llms.txt` e o feed de produtos.

use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde_json::{json, Value};

use crate::{
    models::{collections, products},
    services::{
        catalog::{self, ListProductsFilter, StorefrontProductDetail, StorefrontVariantDto, AFFILIATE_PRODUCT_TYPE},
        collections as collection_service, privacy,
        store_settings::{self, StoreSettingsDto},
        themes::ThemePage,
    },
};

/// Agentes de empresas de IA que respeitam o `robots.txt`.
const AI_CRAWLERS: &[&str] = &[
    "GPTBot",
    "OAI-SearchBot",
    "ChatGPT-User",
    "ClaudeBot",
    "Claude-User",
    "Claude-SearchBot",
    "anthropic-ai",
    "PerplexityBot",
    "Perplexity-User",
    "Google-Extended",
    "Applebot-Extended",
    "CCBot",
    "Bytespider",
    "Amazonbot",
    "meta-externalagent",
    "cohere-ai",
    "DuckAssistBot",
    "MistralAI-User",
];

/// Caminhos com dados de uma pessoa: fora dos buscadores.
const PRIVATE_PATHS: &[&str] = &["cart", "checkout", "account", "orders"];

const LIST_LIMIT: u64 = 100;
const SITEMAP_LIMIT: u64 = 45_000;

/// Public address of the store, from `APP_HOST`. Never taken from the request.
pub fn public_url(ctx: &AppContext) -> String {
    let host = ctx.config.server.host.trim_end_matches('/');
    if host == "http://localhost" {
        format!("{host}:{}", ctx.config.server.port)
    } else {
        host.to_string()
    }
}

#[derive(Debug, Default)]
pub struct PageMeta {
    /// `None` mantém o título do tema.
    pub title: Option<String>,
    pub site_name: String,
    pub description: Option<String>,
    pub canonical: String,
    pub og_type: &'static str,
    pub image: Option<String>,
    /// A imagem é o logo da loja (usada como reserva): o cartão fica `summary`.
    pub image_is_logo: bool,
    /// Largura e altura de `image`, só quando conhecidas.
    pub image_size: Option<(u32, u32)>,
    pub noindex: bool,
    pub not_found: bool,
    pub json_ld: Vec<Value>,
    /// HTML já escapado com o texto da página.
    pub body: Option<String>,
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// JSON seguro dentro de `<script>`: nenhum texto consegue fechar a tag.
fn script_json(value: &Value) -> String {
    value
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

fn summary(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{cut}…")
}

fn absolute(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("{base}/{}", url.trim_start_matches('/'))
    }
}

/// Logo da loja como imagem de compartilhamento. SVG fica de fora: WhatsApp e afins não o mostram.
fn logo_image(base: &str, store: &StoreSettingsDto) -> Option<String> {
    let logo = store.logo_url.as_deref().map(str::trim).filter(|l| !l.is_empty())?;
    let path = logo.split(['?', '#']).next().unwrap_or(logo);
    if path.to_ascii_lowercase().ends_with(".svg") {
        return None;
    }
    Some(absolute(base, logo))
}

/// Imagem própria da página; sem ela, o logo. O booleano diz se foi o logo.
fn image_or_logo(
    own: Option<String>,
    base: &str,
    store: &StoreSettingsDto,
) -> (Option<String>, bool) {
    match own {
        Some(i) => (Some(i), false),
        None => {
            let logo = logo_image(base, store);
            let is_logo = logo.is_some();
            (logo, is_logo)
        }
    }
}

fn decimal(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, (cents % 100).abs())
}

fn money(cents: i64, currency: &str) -> String {
    format!("{} {currency}", decimal(cents))
}

fn clean_slug(segment: &str) -> Option<&str> {
    let ok = !segment.is_empty() && segment.len() <= 200 && !segment.contains(['/', '\\', '\0']);
    ok.then_some(segment)
}

/// Fim de uma tag que começa em `start`, respeitando `>` dentro de aspas.
fn tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, ch) in html[start..].char_indices() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '>' => return Some(start + offset + 1),
            None => {}
        }
    }
    None
}

/// Remove do tema as tags que o core vai escrever, para não haver duplicatas.
fn strip_head_tags(head: &str, replace_title: bool, replace_description: bool) -> String {
    let lower = head.to_ascii_lowercase();
    let mut out = String::with_capacity(head.len());
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = lower[at..].find('<') {
        let start = at + found;
        let rest = &lower[start..];
        if replace_title && rest.starts_with("<title") {
            if let Some(close) = rest.find("</title>") {
                out.push_str(&head[copied..start]);
                at = start + close + "</title>".len();
                copied = at;
                continue;
            }
        }
        let Some(end) = tag_end(head, start) else {
            break;
        };
        let tag = &lower[start..end];
        let drop = if tag.starts_with("<meta") {
            let named = |attr: &str, value: &str| {
                tag.contains(&format!("{attr}=\"{value}"))
                    || tag.contains(&format!("{attr}='{value}"))
            };
            named("property", "og:")
                || named("name", "twitter:")
                || named("name", "robots")
                || (replace_description && named("name", "description"))
        } else {
            tag.starts_with("<link")
                && (tag.contains("rel=\"canonical\"") || tag.contains("rel='canonical'"))
        };
        if drop {
            out.push_str(&head[copied..start]);
            copied = end;
        }
        at = end;
    }
    out.push_str(&head[copied..]);
    out
}

fn head_tags(meta: &PageMeta) -> String {
    let mut tags = String::new();
    let title = meta.title.as_deref().unwrap_or(&meta.site_name);
    if let Some(t) = &meta.title {
        tags.push_str(&format!("<title>{}</title>\n", escape(t)));
    }
    let mut property = |name: &str, value: &str| {
        tags.push_str(&format!(
            "<meta property=\"{name}\" content=\"{}\">\n",
            escape(value)
        ));
    };
    property("og:title", title);
    property("og:site_name", &meta.site_name);
    property("og:type", meta.og_type);
    property("og:url", &meta.canonical);
    if let Some(d) = &meta.description {
        property("og:description", d);
    }
    if let Some(i) = &meta.image {
        property("og:image", i);
        if let Some((w, h)) = meta.image_size {
            property("og:image:width", &w.to_string());
            property("og:image:height", &h.to_string());
        }
    }
    if let Some(d) = &meta.description {
        tags.push_str(&format!(
            "<meta name=\"description\" content=\"{}\">\n",
            escape(d)
        ));
    }
    tags.push_str(&format!(
        "<meta name=\"twitter:card\" content=\"{}\">\n",
        if meta.image.is_some() && !meta.image_is_logo {
            "summary_large_image"
        } else {
            "summary"
        }
    ));
    if meta.noindex || meta.not_found {
        tags.push_str("<meta name=\"robots\" content=\"noindex\">\n");
    } else {
        tags.push_str(&format!(
            "<link rel=\"canonical\" href=\"{}\">\n",
            escape(&meta.canonical)
        ));
    }
    for block in &meta.json_ld {
        tags.push_str(&format!(
            "<script type=\"application/ld+json\">{}</script>\n",
            script_json(block)
        ));
    }
    tags
}

/// Escreve os metadados no `index.html` do tema. Se o HTML não tiver `<head>`, volta intacto.
pub fn inject(html: &str, meta: &PageMeta) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(head_close) = lower.find("</head>") else {
        return html.to_string();
    };
    let head = strip_head_tags(
        &html[..head_close],
        meta.title.is_some(),
        meta.description.is_some(),
    );
    let mut out = format!("{head}{}{}", head_tags(meta), &html[head_close..]);

    if let Some(body) = &meta.body {
        // O tema substitui o conteúdo do elemento de montagem quando inicia.
        let block = format!(
            "<div data-oxid-seo style=\"max-width:48rem;margin:0 auto;padding:1.5rem;font-family:system-ui,sans-serif\">{body}</div>"
        );
        let mount = ["<div id=\"app\"></div>", "<div id=\"root\"></div>"]
            .iter()
            .find(|m| out.contains(**m));
        if let Some(mount) = mount {
            let filled = mount.replace("></div>", &format!(">{block}</div>"));
            out = out.replacen(mount, &filled, 1);
        } else if let Some(body_close) = out.to_ascii_lowercase().rfind("</body>") {
            out.insert_str(body_close, &format!("<noscript>{block}</noscript>\n"));
        }
    }
    out
}

fn is_available(v: &StorefrontVariantDto) -> bool {
    v.available_stock > 0
}

fn product_image(base: &str, p: &StorefrontProductDetail) -> Option<String> {
    p.images.first().map(|i| absolute(base, &i.url))
}

fn product_page(
    base: &str,
    store: &StoreSettingsDto,
    tree: &[collections::Model],
    p: StorefrontProductDetail,
) -> PageMeta {
    let url = format!("{base}/p/{}", p.slug);
    let currency = &store.default_currency;
    let title = p.seo_title.clone().unwrap_or_else(|| p.title.clone());
    let description = p
        .seo_description
        .clone()
        .or_else(|| p.description.clone())
        .map(|d| summary(&d, 160))
        .filter(|d| !d.is_empty());
    let own_image = product_image(base, &p);
    let (image, image_is_logo) = image_or_logo(own_image.clone(), base, store);

    let sells_locally = !p.subscription_only && !p.price_on_request
        && p.product_type != AFFILIATE_PRODUCT_TYPE;
    let for_sale: &[_] = if sells_locally { &p.variants } else { &[] };
    let offers: Vec<Value> = for_sale
        .iter()
        .map(|v| {
            let mut offer = json!({
                "@type": "Offer",
                "sku": v.sku,
                "name": v.title,
                "price": decimal(v.price_cents),
                "priceCurrency": currency,
                "availability": if is_available(v) {
                    "https://schema.org/InStock"
                } else {
                    "https://schema.org/OutOfStock"
                },
                "url": url,
            });
            if let Some(gtin) = &v.gtin {
                offer["gtin"] = json!(gtin);
            }
            offer
        })
        .collect();
    let mut data = json!({
        "@context": "https://schema.org",
        "@type": "Product",
        "name": p.title,
        "url": url,
        "image": p.images.iter().map(|i| absolute(base, &i.url)).collect::<Vec<_>>(),
        "offers": offers,
    });
    if let Some(affiliate_url) = p.affiliate_url.as_deref().filter(|_| p.product_type == AFFILIATE_PRODUCT_TYPE) {
        data["offers"] = json!([{ "@type": "Offer", "url": affiliate_url }]);
    } else if !sells_locally {
        data.as_object_mut().map(|d| d.remove("offers"));
    }
    if let Some(d) = &p.description {
        data["description"] = json!(summary(d, 5000));
    }
    let brand = p
        .brand
        .clone()
        .or_else(|| p.manufacturer.as_ref().map(|m| m.name.clone()));
    if let Some(brand) = &brand {
        data["brand"] = json!({ "@type": "Brand", "name": brand });
    }
    let breadcrumbs = p.collections.first().map(|c| {
        let above = collection_service::ancestors(tree, c.id);
        let path = above.iter().rev().filter_map(|id| tree.iter().find(|n| n.id == *id)).chain([c]);
        let mut crumbs = vec![(store.store_name.clone(), format!("{base}/"))];
        crumbs.extend(path.map(|n| (n.name.clone(), format!("{base}/c/{}", n.slug))));
        crumbs.push((p.title.clone(), url.clone()));
        let items: Vec<_> = crumbs
            .iter()
            .enumerate()
            .map(|(i, (name, item))| {
                json!({ "@type": "ListItem", "position": i + 1, "name": name, "item": item })
            })
            .collect();
        json!({
            "@context": "https://schema.org",
            "@type": "BreadcrumbList",
            "itemListElement": items,
        })
    });

    let mut body = format!("<h1>{}</h1>", escape(&p.title));
    if let Some(brand) = &brand {
        body.push_str(&format!("<p>{}</p>", escape(brand)));
    }
    if let Some(src) = &own_image {
        body.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\" width=\"480\">",
            escape(src),
            escape(&p.title)
        ));
    }
    if let Some(d) = &p.description {
        body.push_str(&format!(
            "<p style=\"white-space:pre-line\">{}</p>",
            escape(d)
        ));
    }
    body.push_str("<ul>");
    for v in for_sale {
        body.push_str(&format!(
            "<li>{}: {}{}</li>",
            escape(&v.title),
            escape(&money(v.price_cents, currency)),
            if is_available(v) { "" } else { " (0)" }
        ));
    }
    body.push_str("</ul>");

    PageMeta {
        title: Some(format!("{title} · {}", store.store_name)),
        site_name: store.store_name.clone(),
        description,
        canonical: url,
        og_type: "product",
        image,
        image_is_logo,
        json_ld: std::iter::once(data).chain(breadcrumbs).collect(),
        body: Some(body),
        ..Default::default()
    }
}

fn product_links(base: &str, currency: &str, items: &[StorefrontProductDetail]) -> String {
    let mut html = String::from("<ul>");
    for p in items {
        let price = p
            .variants
            .iter()
            .filter(|_| !p.subscription_only && !p.price_on_request)
            .map(|v| v.price_cents)
            .min();
        html.push_str(&format!(
            "<li><a href=\"{}\">{}</a>{}</li>",
            escape(&format!("{base}/p/{}", p.slug)),
            escape(&p.title),
            price.map_or_else(String::new, |c| format!(
                ": {}",
                escape(&money(c, currency))
            ))
        ));
    }
    html.push_str("</ul>");
    html
}

fn collection_links(base: &str, items: &[collections::Model]) -> String {
    let mut html = String::from("<ul>");
    for c in items {
        html.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>",
            escape(&format!("{base}/c/{}", c.slug)),
            escape(&c.name)
        ));
    }
    html.push_str("</ul>");
    html
}

async fn newest_products(
    ctx: &AppContext,
    collection: Option<String>,
    page: u64,
) -> Result<catalog::PaginatedStorefrontProducts> {
    catalog::list_storefront_products(
        ctx,
        ListProductsFilter {
            status: None,
            search: None,
            collection,
            tag: None,
            manufacturer: None,
            page: Some(page),
            per_page: Some(LIST_LIMIT),
        },
    )
    .await
}

fn plain_page(base: &str, store: &StoreSettingsDto, path: &str) -> PageMeta {
    PageMeta {
        site_name: store.store_name.clone(),
        canonical: format!("{base}/{path}"),
        og_type: "website",
        image: logo_image(base, store),
        image_is_logo: true,
        ..Default::default()
    }
}

/// Metadados da rota pedida. As rotas `/p/{slug}` e `/c/{slug}` são o contrato dos temas.
pub async fn page(ctx: &AppContext, path: &str, theme: &[ThemePage]) -> Result<PageMeta> {
    let base = public_url(ctx);
    let store = store_settings::get_settings(ctx).await?;
    let path = path.trim_matches('/');
    let path = if path == "index.html" { "" } else { path };
    let (first, rest) = path.split_once('/').unwrap_or((path, ""));

    if PRIVATE_PATHS.contains(&first) {
        return Ok(PageMeta {
            noindex: true,
            ..plain_page(&base, &store, path)
        });
    }

    let missing = || PageMeta {
        not_found: true,
        ..plain_page(&base, &store, path)
    };

    match (first, clean_slug(rest)) {
        ("p", Some(slug)) => match catalog::get_storefront_product_by_slug(ctx, slug).await {
            Ok(product) => {
                    let tree = collection_service::list_collections(ctx).await?;
                    Ok(product_page(&base, &store, &tree, product))
                }
            Err(Error::NotFound) => Ok(missing()),
            Err(err) => Err(err),
        },
        ("c", Some(slug)) => {
            let Some(col) = collections::Entity::find()
                .filter(collections::Column::Slug.eq(slug))
                .one(&ctx.db)
                .await?
            else {
                return Ok(missing());
            };
            let items = newest_products(ctx, Some(col.slug.clone()), 1).await?.items;
            let mut body = format!("<h1>{}</h1>", escape(&col.name));
            if let Some(d) = &col.description {
                body.push_str(&format!("<p>{}</p>", escape(d)));
            }
            body.push_str(&product_links(&base, &store.default_currency, &items));
            let url = format!("{base}/c/{}", col.slug);
            let (image, image_is_logo) = image_or_logo(
                items.first().and_then(|p| product_image(&base, p)),
                &base,
                &store,
            );
            Ok(PageMeta {
                title: Some(format!("{} · {}", col.name, store.store_name)),
                description: col.description.as_deref().map(|d| summary(d, 160)),
                image,
                image_is_logo,
                json_ld: vec![json!({
                    "@context": "https://schema.org",
                    "@type": "CollectionPage",
                    "name": col.name,
                    "url": url,
                })],
                body: Some(body),
                canonical: url,
                ..plain_page(&base, &store, path)
            })
        }
        (slug @ ("privacy" | "terms"), None) => {
            let Some(legal) = privacy::published_page(ctx, slug).await? else {
                return Ok(plain_page(&base, &store, path));
            };
            Ok(PageMeta {
                title: Some(format!("{} · {}", legal.title, store.store_name)),
                body: Some(format!(
                    "<h1>{}</h1>{}",
                    escape(&legal.title),
                    text_html(&legal.content)
                )),
                ..plain_page(&base, &store, path)
            })
        }
        _ if path.is_empty() => {
            let items = newest_products(ctx, None, 1).await?.items;
            let cols = collection_service::list_collections(ctx).await?;
            let mut organization = json!({
                "@context": "https://schema.org",
                "@type": "Organization",
                "name": store.store_name,
                "url": format!("{base}/"),
            });
            if let Some(email) = &store.support_email {
                organization["email"] = json!(email);
            }
            let mut body = format!("<h1>{}</h1>", escape(&store.store_name));
            if let Some(d) = &store.store_description {
                body.push_str(&format!("<p>{}</p>", escape(d)));
            }
            body.push_str(&collection_links(&base, &cols));
            body.push_str(&product_links(&base, &store.default_currency, &items));
            Ok(PageMeta {
                title: Some(store.store_name.clone()),
                description: store.store_description.as_deref().map(|d| summary(d, 160)),
                json_ld: vec![organization],
                body: Some(body),
                ..plain_page(&base, &store, "")
            })
        }
        _ => Ok(match theme.iter().find(|p| p.path[1..] == *path) {
            Some(own) => theme_page(&base, &store, own),
            None => PageMeta {
                description: store.store_description.as_deref().map(|d| summary(d, 160)),
                ..plain_page(&base, &store, path)
            },
        }),
    }
}

fn theme_page(base: &str, store: &StoreSettingsDto, own: &ThemePage) -> PageMeta {
    let description = own.description.as_deref().unwrap_or(&own.content);
    PageMeta {
        title: Some(format!("{} · {}", own.title, store.store_name)),
        description: Some(summary(description, 160)).filter(|d| !d.is_empty()),
        body: Some(format!(
            "<h1>{}</h1>{}",
            escape(&own.title),
            text_html(&own.content)
        )),
        ..plain_page(base, store, &own.path[1..])
    }
}

/// Texto simples das páginas legais: parágrafos, títulos com `## ` e listas com `- `.
fn text_html(content: &str) -> String {
    content
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty())
        .map(|block| {
            if let Some(title) = block.strip_prefix("## ") {
                format!("<h2>{}</h2>", escape(title))
            } else if block.lines().all(|line| line.starts_with("- ")) {
                let items: String = block
                    .lines()
                    .map(|line| format!("<li>{}</li>", escape(&line[2..])))
                    .collect();
                format!("<ul>{items}</ul>")
            } else {
                format!("<p style=\"white-space:pre-line\">{}</p>", escape(block))
            }
        })
        .collect()
}

fn robots_body(base: &str, allow_ai: bool) -> String {
    let private = std::iter::once("admin")
        .chain(PRIVATE_PATHS.iter().copied())
        .map(|p| format!("Disallow: /{p}\n"))
        .collect::<String>();
    let mut out = format!("User-agent: *\nAllow: /\n{private}\n");
    if !allow_ai {
        for agent in AI_CRAWLERS {
            out.push_str(&format!("User-agent: {agent}\n"));
        }
        out.push_str("Disallow: /\n\n");
    }
    out.push_str(&format!("Sitemap: {base}/sitemap.xml\n"));
    out
}

pub async fn robots(ctx: &AppContext) -> Result<String> {
    let store = store_settings::get_settings(ctx).await?;
    Ok(robots_body(&public_url(ctx), store.allow_ai_crawlers))
}

pub async fn sitemap(ctx: &AppContext, theme: &[ThemePage]) -> Result<String> {
    let base = public_url(ctx);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    let mut add = |url: String, updated: Option<String>| {
        let lastmod = updated.map_or_else(String::new, |d| format!("<lastmod>{d}</lastmod>"));
        xml.push_str(&format!(
            "<url><loc>{}</loc>{lastmod}</url>\n",
            escape(&url)
        ));
    };
    add(format!("{base}/"), None);
    for own in theme {
        add(format!("{base}{}", own.path), None);
    }
    for slug in privacy::PAGE_SLUGS {
        if let Some(page) = privacy::published_page(ctx, slug).await? {
            add(
                format!("{base}/{slug}"),
                page.updated_at.map(|d| d.to_rfc3339()),
            );
        }
    }
    for c in collection_service::list_collections(ctx).await? {
        add(
            format!("{base}/c/{}", c.slug),
            Some(c.updated_at.to_rfc3339()),
        );
    }
    let rows = products::Entity::find()
        .filter(products::Column::Status.eq("active"))
        .order_by_desc(products::Column::UpdatedAt)
        .limit(SITEMAP_LIMIT)
        .all(&ctx.db)
        .await?;
    for p in rows {
        add(
            format!("{base}/p/{}", p.slug),
            Some(p.updated_at.to_rfc3339()),
        );
    }
    xml.push_str("</urlset>\n");
    Ok(xml)
}

async fn all_products(ctx: &AppContext) -> Result<Vec<StorefrontProductDetail>> {
    let mut items = Vec::new();
    let mut page = 1;
    loop {
        let batch = newest_products(ctx, None, page).await?;
        let total = batch.total;
        let empty = batch.items.is_empty();
        items.extend(batch.items);
        if empty || items.len() as u64 >= total.min(SITEMAP_LIMIT) {
            return Ok(items);
        }
        page += 1;
    }
}

fn markdown_line(text: &str) -> String {
    summary(text, 200).replace(['[', ']'], "")
}

/// `None` quando a loja bloqueia rastreadores de IA.
pub async fn llms(ctx: &AppContext) -> Result<Option<String>> {
    let store = store_settings::get_settings(ctx).await?;
    if !store.allow_ai_crawlers {
        return Ok(None);
    }
    let base = public_url(ctx);
    let mut out = format!("# {}\n\n", markdown_line(&store.store_name));
    if let Some(d) = &store.store_description {
        out.push_str(&format!("> {}\n\n", markdown_line(d)));
    }
    out.push_str(&format!(
        "Prices are in {}.\n\n## Data\n\n{feed}- [Sitemap]({base}/sitemap.xml)\n- [Public catalog API]({base}/api/v1/storefront/products)\n",
        store.default_currency,
        feed = if store.merchant_feed_enabled {
            format!("- [Product feed]({base}/feeds/products.xml)\n")
        } else {
            String::new()
        }
    ));
    let cols = collection_service::list_collections(ctx).await?;
    if !cols.is_empty() {
        out.push_str("\n## Collections\n\n");
        for c in cols {
            out.push_str(&format!(
                "- [{}]({base}/c/{})\n",
                markdown_line(&c.name),
                c.slug
            ));
        }
    }
    let items = newest_products(ctx, None, 1).await?.items;
    if !items.is_empty() {
        out.push_str("\n## Newest products\n\n");
        for p in items {
            let price = p
            .variants
            .iter()
            .filter(|_| !p.subscription_only && !p.price_on_request)
            .map(|v| v.price_cents)
            .min();
            out.push_str(&format!(
                "- [{}]({base}/p/{}){}\n",
                markdown_line(&p.title),
                p.slug,
                price.map_or_else(String::new, |c| format!(
                    ": from {}",
                    money(c, &store.default_currency)
                ))
            ));
        }
    }
    Ok(Some(out))
}

/// XML 1.0 não aceita a maioria dos caracteres de controle.
fn xml_text(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    escape(&clean)
}

/// RSS 2.0 no formato do Google Merchant Center: um item por variação.
fn feed_body(base: &str, store: &StoreSettingsDto, items: &[StorefrontProductDetail]) -> String {
    let currency = &store.default_currency;
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\" xmlns:g=\"http://base.google.com/ns/1.0\">\n<channel>\n<title>{}</title>\n<link>{}/</link>\n<description>{}</description>\n",
        xml_text(&store.store_name),
        xml_text(base),
        xml_text(store.store_description.as_deref().unwrap_or(&store.store_name)),
    );
    // The feed is for single purchases.
    for p in items.iter().filter(|p| !p.subscription_only && !p.price_on_request) {
        for v in &p.variants {
            let mut field = String::new();
            let mut add = |name: &str, value: &str| {
                field.push_str(&format!("<{name}>{}</{name}>", xml_text(value)));
            };
            add("g:id", &v.sku);
            add("g:item_group_id", &p.id.to_string());
            add("g:title", &format!("{} - {}", p.title, v.title));
            add(
                "g:description",
                &summary(p.description.as_deref().unwrap_or(&p.title), 5000),
            );
            add("g:link", &format!("{base}/p/{}", p.slug));
            let image = v
                .image_url
                .as_deref()
                .map(|u| absolute(base, u))
                .or_else(|| product_image(base, p));
            if let Some(image) = image {
                add("g:image_link", &image);
            }
            add(
                "g:availability",
                if is_available(v) {
                    "in_stock"
                } else {
                    "out_of_stock"
                },
            );
            match v.compare_at_price_cents.filter(|c| *c > v.price_cents) {
                Some(full) => {
                    add("g:price", &money(full, currency));
                    add("g:sale_price", &money(v.price_cents, currency));
                }
                None => add("g:price", &money(v.price_cents, currency)),
            }
            if let Some(brand) = p
                .brand
                .as_deref()
                .or_else(|| p.manufacturer.as_ref().map(|m| m.name.as_str()))
            {
                add("g:brand", brand);
            }
            if let Some(gtin) = &v.gtin {
                add("g:gtin", gtin);
            }
            xml.push_str(&format!("<item>{field}</item>\n"));
        }
    }
    xml.push_str("</channel>\n</rss>\n");
    xml
}

/// `None` while the built-in Google Merchant Center plugin is off.
pub async fn product_feed(ctx: &AppContext) -> Result<Option<String>> {
    let store = store_settings::get_settings(ctx).await?;
    if !store.merchant_feed_enabled {
        return Ok(None);
    }
    let items = all_products(ctx).await?;
    Ok(Some(feed_body(&public_url(ctx), &store, &items)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> PageMeta {
        PageMeta {
            title: Some("A \"tee\" <b>".into()),
            site_name: "Shop".into(),
            description: Some("New & soft".into()),
            canonical: "https://shop.test/p/tee".into(),
            og_type: "product",
            json_ld: vec![json!({ "name": "</script><script>alert(1)</script>" })],
            body: Some("<h1>Tee</h1>".into()),
            ..Default::default()
        }
    }

    const THEME: &str = r#"<!doctype html><html><head><meta charset="UTF-8">
<TITLE>Theme</TITLE><meta name="description" content="a > b"><meta property="og:title" content="old">
<link rel="canonical" href="/old"></head><body><div id="app"></div></body></html>"#;

    #[test]
    fn writes_tags_once_and_escapes_catalog_text() {
        let html = inject(THEME, &meta());
        assert_eq!(html.matches("<title>").count(), 1);
        assert!(html.contains("<title>A &quot;tee&quot; &lt;b&gt;</title>"));
        assert_eq!(html.matches("name=\"description\"").count(), 1);
        assert_eq!(html.matches("og:title").count(), 1);
        assert_eq!(html.matches("rel=\"canonical\"").count(), 1);
        assert!(!html.contains("Theme</TITLE>") && !html.contains("content=\"old\""));
        assert!(!html.contains("</script><script>alert"));
        assert!(html.contains("<div id=\"app\"><div data-oxid-seo"));
        assert!(html.contains("<meta charset=\"UTF-8\">"));
    }

    #[test]
    fn keeps_the_theme_title_and_hides_private_pages() {
        let html = inject(
            THEME,
            &PageMeta {
                noindex: true,
                site_name: "Shop".into(),
                og_type: "website",
                ..Default::default()
            },
        );
        assert!(html.contains("<TITLE>Theme</TITLE>"));
        assert!(html.contains("content=\"a > b\""));
        assert!(html.contains("content=\"noindex\""));
        assert!(!html.contains("rel=\"canonical\""));
    }

    fn store(logo: Option<&str>) -> StoreSettingsDto {
        StoreSettingsDto {
            store_name: "Shop".into(),
            store_description: None,
            support_email: None,
            default_locale: "en".into(),
            default_currency: "USD".into(),
            accepted_currencies: vec![],
            country_code: "US".into(),
            timezone: "UTC".into(),
            weight_unit: "kg".into(),
            dimension_unit: "cm".into(),
            shipping_origin_zip: None,
            allow_ai_crawlers: false,
            merchant_feed_enabled: false,
            show_cookie_notice: false,
            customer_messages_enabled: false,
            reviews_enabled: false,
            require_customer_document: false,
            whatsapp_number: None,
            price_request_url: None,
            customer_login_mode: "password".into(),
            tracking_scripts: vec![],
            brand_color: None,
            logo_url: logo.map(Into::into),
            alert_digest_enabled: false,
            installment_rules: vec![],
            min_installment_cents: 500,
            min_installments_order_cents: 0,
            updated_at: chrono::Utc::now().fixed_offset(),
        }
    }

    fn head(meta: &PageMeta) -> String {
        head_tags(meta)
    }

    #[test]
    fn home_shares_the_logo_as_a_small_card() {
        let meta = plain_page("https://shop.test", &store(Some("/uploads/logo.png?v=2")), "");
        let tags = head(&meta);
        assert!(tags.contains("og:image\" content=\"https://shop.test/uploads/logo.png?v=2\""));
        assert!(tags.contains("twitter:card\" content=\"summary\""));
        assert!(!tags.contains("og:image:width"));
    }

    #[test]
    fn home_without_a_logo_has_no_image() {
        let tags = head(&plain_page("https://shop.test", &store(None), ""));
        assert!(!tags.contains("og:image"));
        let tags = head(&plain_page("https://shop.test", &store(Some("  ")), ""));
        assert!(!tags.contains("og:image"));
    }

    #[test]
    fn svg_logo_is_not_used() {
        for logo in ["/logo.svg", "https://cdn.test/Logo.SVG?v=1"] {
            let tags = head(&plain_page("https://shop.test", &store(Some(logo)), ""));
            assert!(!tags.contains("og:image"), "{logo}");
        }
    }

    #[test]
    fn own_image_beats_the_logo() {
        let st = store(Some("/logo.png"));
        let (image, is_logo) = image_or_logo(Some("https://shop.test/tee.jpg".into()), "https://shop.test", &st);
        let tags = head(&PageMeta {
            image,
            image_is_logo: is_logo,
            ..meta()
        });
        assert!(tags.contains("og:image\" content=\"https://shop.test/tee.jpg\""));
        assert!(!tags.contains("logo.png"));
        assert!(tags.contains("summary_large_image"));
    }

    #[test]
    fn writes_image_size_only_when_known() {
        let tags = head(&PageMeta {
            image: Some("https://shop.test/a.jpg".into()),
            image_size: Some((1200, 630)),
            ..meta()
        });
        assert!(tags.contains("og:image:width\" content=\"1200\""));
        assert!(tags.contains("og:image:height\" content=\"630\""));
    }

    #[test]
    fn falls_back_to_noscript_without_an_empty_mount() {
        let html = inject("<head></head><body><main>x</main></body>", &meta());
        assert!(html.contains("<noscript><div data-oxid-seo"));
    }

    #[test]
    fn robots_blocks_ai_agents_only_when_asked() {
        assert!(!robots_body("https://s", true).contains("GPTBot"));
        let blocked = robots_body("https://s", false);
        assert!(blocked.contains("User-agent: GPTBot\n"));
        assert!(blocked.contains("Disallow: /\n"));
        assert!(blocked.contains("Sitemap: https://s/sitemap.xml"));
    }

    #[test]
    fn legal_text_becomes_escaped_html() {
        let html = text_html("## A <b>\n\n- one\n- two\n\nfree & clear");
        assert_eq!(
            html,
            "<h2>A &lt;b&gt;</h2><ul><li>one</li><li>two</li></ul><p style=\"white-space:pre-line\">free &amp; clear</p>"
        );
    }

    #[test]
    fn formats_money_and_summaries() {
        assert_eq!(money(1205, "BRL"), "12.05 BRL");
        assert_eq!(summary("one  two\nthree", 100), "one two three");
        assert_eq!(summary("alpha beta gamma", 12), "alpha beta…");
        assert_eq!(
            absolute("https://s", "/media/a.png"),
            "https://s/media/a.png"
        );
    }
}
