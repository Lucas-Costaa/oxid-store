//! The wording of the messages the core sends, in the store language (`pt-BR`, `es`, otherwise
//! English). Every message is a template with `{variables}`; the owner can replace the subject and
//! text of each one (see `email_templates`).

use serde_json::Value;

use crate::services::{
    invoices::InvoiceView,
    mail::{Email, Item, Tpl},
};

const REFUND_VARS: &[&str] = &["order", "total", "refund", "order_link"];
const ORDER_VARS: &[&str] =
    &["order", "total", "items", "totals", "address", "payment_method", "order_link"];

#[derive(Clone, Copy, Debug)]
pub enum Language {
    Portuguese,
    Spanish,
    English,
}

impl Language {
    pub fn from_locale(locale: &str) -> Self {
        let locale = locale.to_ascii_lowercase();
        if locale.starts_with("pt") {
            Self::Portuguese
        } else if locale.starts_with("es") {
            Self::Spanish
        } else {
            Self::English
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Portuguese => "pt",
            Self::Spanish => "es",
            Self::English => "en",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::from_locale(code)
    }

    pub fn pick<'a>(self, pt: &'a str, es: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Portuguese => pt,
            Self::Spanish => es,
            Self::English => en,
        }
    }
}

/// One editable message. `subject` and `body` are `[pt, es, en]`.
pub struct Template {
    pub key: &'static str,
    /// The `{names}` the text may use.
    pub vars: &'static [&'static str],
    pub subject: [&'static str; 3],
    pub body: [&'static str; 3],
}

pub const TEMPLATES: &[Template] = &[
    Template {
        key: "order.pending_payment",
        vars: ORDER_VARS,
        subject: ["Pedido recebido {order}", "Pedido recibido {order}", "Order received {order}"],
        body: [
            "Olá!\n\nRecebemos o pedido {order}. Avisaremos quando o pagamento for confirmado.\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nRecibimos el pedido {order}. Le avisaremos cuando se confirme el pago.\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nWe received order {order}. We will tell you when the payment is confirmed.\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.paid",
        vars: ORDER_VARS,
        subject: ["Pagamento confirmado {order}", "Pago confirmado {order}", "Payment confirmed {order}"],
        body: [
            "Olá!\n\nO pagamento do pedido {order} foi confirmado. Obrigado pela compra!\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nSe confirmó el pago del pedido {order}. ¡Gracias por su compra!\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nThe payment for order {order} is confirmed. Thank you for your purchase!\n\n{items}\n\n{totals}\n\n{payment_method}\n\n{address}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.shipped",
        vars: ORDER_VARS,
        subject: ["Pedido enviado {order}", "Pedido enviado {order}", "Order shipped {order}"],
        body: [
            "Olá!\n\nO pedido {order} foi enviado.\n\n{items}\n\n{address}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nEl pedido {order} fue enviado.\n\n{items}\n\n{address}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nOrder {order} is on its way.\n\n{items}\n\n{address}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.delivered",
        vars: ORDER_VARS,
        subject: ["Pedido entregue {order}", "Pedido entregado {order}", "Order delivered {order}"],
        body: [
            "Olá!\n\nO pedido {order} foi marcado como entregue.\n\n{items}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nEl pedido {order} figura como entregado.\n\n{items}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nOrder {order} was marked as delivered.\n\n{items}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.canceled",
        vars: ORDER_VARS,
        subject: ["Pedido cancelado {order}", "Pedido cancelado {order}", "Order canceled {order}"],
        body: [
            "Olá!\n\nO pedido {order} foi cancelado.\n\n{items}\n\n{totals}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nEl pedido {order} fue cancelado.\n\n{items}\n\n{totals}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nOrder {order} was canceled.\n\n{items}\n\n{totals}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.processing",
        vars: ORDER_VARS,
        subject: ["Pedido em preparo {order}", "Pedido en preparación {order}", "Preparing order {order}"],
        body: [
            "Olá!\n\nO pedido {order} está sendo preparado. Avisaremos quando for enviado.\n\n{items}\n\n{address}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nEstamos preparando el pedido {order}. Le avisaremos cuando se envíe.\n\n{items}\n\n{address}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nWe are preparing order {order}. We will tell you when it ships.\n\n{items}\n\n{address}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.returned",
        vars: ORDER_VARS,
        subject: ["Devolução recebida {order}", "Devolución recibida {order}", "Return received {order}"],
        body: [
            "Olá!\n\nRecebemos de volta os produtos do pedido {order}.\n\n{items}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nRecibimos de vuelta los productos del pedido {order}.\n\n{items}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nThe products of order {order} are back with us.\n\n{items}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.invoice",
        vars: ORDER_VARS,
        subject: ["Nota fiscal do pedido {order}", "Factura del pedido {order}", "Invoice for order {order}"],
        body: [
            "Olá!\n\nA nota fiscal do pedido {order} foi emitida.\n\n{items}\n\n{totals}\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nSe emitió la factura del pedido {order}.\n\n{items}\n\n{totals}\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nThe invoice for order {order} was issued.\n\n{items}\n\n{totals}\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "order.refunded",
        vars: REFUND_VARS,
        subject: ["Estorno do pedido {order}", "Reembolso del pedido {order}", "Refund for order {order}"],
        body: [
            "Olá!\n\nFizemos o estorno de {refund} do pedido {order}. O prazo para o valor aparecer depende do banco ou da operadora do cartão.\n\nAcompanhe o pedido:\n{order_link}",
            "¡Hola!\n\nReembolsamos {refund} del pedido {order}. El plazo para ver el dinero depende del banco o de la tarjeta.\n\nSiga su pedido:\n{order_link}",
            "Hello!\n\nWe refunded {refund} for order {order}. How soon the money shows depends on your bank or card issuer.\n\nFollow your order:\n{order_link}",
        ],
    },
    Template {
        key: "downloads",
        vars: &["order", "downloads"],
        subject: ["Seus downloads", "Sus descargas", "Your downloads"],
        body: [
            "Downloads do pedido {order}.\n\n{downloads}",
            "Descargas del pedido {order}.\n\n{downloads}",
            "Downloads for order {order}.\n\n{downloads}",
        ],
    },
    Template {
        key: "subscription.renewal",
        vars: &["plan", "amount", "date", "payment", "order_link"],
        subject: [
            "Sua assinatura renova em {date}",
            "Su suscripción se renueva el {date}",
            "Your subscription renews on {date}",
        ],
        body: [
            "Olá!\n\nA assinatura {plan} renova em {date}, no valor de {amount}.\n\n{payment}\n{order_link}",
            "¡Hola!\n\nLa suscripción {plan} se renueva el {date}, por {amount}.\n\n{payment}\n{order_link}",
            "Hello!\n\nYour {plan} subscription renews on {date} for {amount}.\n\n{payment}\n{order_link}",
        ],
    },
    Template {
        key: "subscription.past_due",
        vars: &["plan"],
        subject: [
            "Pagamento da assinatura pendente",
            "Pago de la suscripción pendiente",
            "Subscription payment due",
        ],
        body: [
            "O pagamento da assinatura {plan} está pendente. Pague o pedido na sua conta para manter o acesso.",
            "El pago de la suscripción {plan} está pendiente. Pague el pedido en su cuenta para mantener el acceso.",
            "The payment for your {plan} subscription is due. Pay the order in your account to keep access.",
        ],
    },
    Template {
        key: "subscription.suspended",
        vars: &["plan"],
        subject: ["Assinatura encerrada", "Suscripción finalizada", "Subscription ended"],
        body: [
            "A assinatura {plan} foi encerrada por falta de pagamento.",
            "La suscripción {plan} finalizó por falta de pago.",
            "Your {plan} subscription ended because it was not paid.",
        ],
    },
    Template {
        key: "subscription.canceled",
        vars: &["plan"],
        subject: ["Assinatura cancelada", "Suscripción cancelada", "Subscription canceled"],
        body: [
            "A assinatura {plan} foi cancelada e não será mais cobrada.",
            "La suscripción {plan} fue cancelada y no se cobrará más.",
            "Your {plan} subscription is canceled and will not be charged again.",
        ],
    },
    Template {
        key: "password_reset",
        vars: &["link"],
        subject: ["Sua senha de acesso", "Su contraseña de acceso", "Your password"],
        body: [
            "Para criar a sua senha, abra o link abaixo. Ele vale por 1 hora.\n{link}\nSe você não pediu isso, ignore esta mensagem.",
            "Para crear su contraseña, abra el siguiente enlace. Vale por 1 hora.\n{link}\nSi no lo pidió, ignore este mensaje.",
            "To choose your password, open the link below. It is valid for 1 hour.\n{link}\nIf you did not ask for it, ignore this message.",
        ],
    },
    Template {
        key: "sign_in_code",
        vars: &["code"],
        subject: ["Código de acesso", "Código de acceso", "Sign-in code"],
        body: [
            "Seu código de acesso ao painel é {code}.\nEle vale por 10 minutos. Se você não tentou entrar, troque a sua senha.",
            "Su código de acceso al panel es {code}.\nVale por 10 minutos. Si no intentó entrar, cambie su contraseña.",
            "Your code to sign in to the Admin is {code}.\nIt is valid for 10 minutes. If you did not try to sign in, change your password.",
        ],
    },
    Template {
        key: "customer_sign_in_code",
        vars: &["code"],
        subject: ["Seu código de acesso", "Su código de acceso", "Your sign-in code"],
        body: [
            "Seu código para entrar na loja é {code}.\nEle vale por 10 minutos. Se você não pediu, ignore esta mensagem.",
            "Su código para entrar en la tienda es {code}.\nVale por 10 minutos. Si no lo pidió, ignore este mensaje.",
            "Your code to sign in to the store is {code}.\nIt is valid for 10 minutes. If you did not ask for it, ignore this message.",
        ],
    },
    Template {
        key: "test",
        vars: &[],
        subject: ["E-mail de teste", "Correo de prueba", "Test e-mail"],
        body: [
            "O envio de e-mail da loja está funcionando.",
            "El envío de correo de la tienda funciona.",
            "Your store can send e-mail.",
        ],
    },
];

/// Internal admin e-mail, kept out of `TEMPLATES` so it does not appear in customer e-mail settings.
const ALERT_DIGEST: Template = Template {
    key: "admin.alert_digest",
    vars: &["alerts", "admin_link"],
    subject: [
        "Alertas urgentes na loja",
        "Alertas urgentes en la tienda",
        "Urgent store alerts",
    ],
    body: [
        "Os seguintes alertas urgentes precisam de atenção:\n\n{alerts}\n\nAbra o painel:\n{admin_link}",
        "Las siguientes alertas urgentes necesitan atención:\n\n{alerts}\n\nAbra el panel:\n{admin_link}",
        "The following urgent alerts need your attention:\n\n{alerts}\n\nOpen the Admin:\n{admin_link}",
    ],
};

pub fn template(key: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.key == key)
}

fn index(language: Language) -> usize {
    match language {
        Language::Portuguese => 0,
        Language::Spanish => 1,
        Language::English => 2,
    }
}

/// The built-in subject and text of a template, in a language.
pub fn defaults(key: &str, language: Language) -> Option<(&'static str, &'static str)> {
    let t = template(key)?;
    let i = index(language);
    Some((t.subject[i], t.body[i]))
}

/// Replaces each `{name}` the lookup knows, in one pass, so a value that itself holds `{braces}` is
/// never replaced again. Other braces stay as they are.
pub fn replace_tokens(text: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}').map(|end| (end, lookup(&after[..end]))) {
            Some((end, Some(value))) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Replaces `{name}` with each value.
pub fn fill(text: &str, vars: &[(&'static str, String)]) -> String {
    replace_tokens(text, &|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()))
}

/// Builds the message from a subject and text with `{variables}`, then the automatic extras and the
/// store signature.
pub fn compose(tpl: &Tpl, to: &str, subject: &str, body: &str) -> Email {
    let mut text = fill(body, &tpl.vars);
    // A variable with no value must not leave a hole in the message.
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    let mut text = text.trim().to_string();
    if let Some(extra) = &tpl.extra {
        text = format!("{text}\n\n{extra}");
    }
    Email {
        to: to.to_string(),
        subject: format!("{} · {}", fill(subject, &tpl.vars).replace('\n', " "), tpl.store),
        body: format!("{text}\n\n{}\n", tpl.store),
        template: Some(tpl.clone()),
        html: None,
    }
}

fn build(
    language: Language,
    key: &'static str,
    store: &str,
    to: &str,
    vars: Vec<(&'static str, String)>,
) -> Email {
    let tpl = Tpl { key, language, store: store.to_string(), vars, extra: None, items: Vec::new() };
    let (subject, body) = defaults(key, language).unwrap_or(("", ""));
    compose(&tpl, to, subject, body)
}

/// Adds text the owner cannot edit (tracking, download links) below the message.
pub fn with_extra(email: Email, block: String) -> Email {
    let Some(mut tpl) = email.template.clone() else {
        return Email { body: format!("{}\n\n{block}\n", email.body.trim_end()), ..email };
    };
    tpl.extra = Some(block);
    let (subject, body) = defaults(tpl.key, tpl.language).unwrap_or(("", ""));
    compose(&tpl, &email.to, subject, body)
}

pub fn sign_in_code(language: Language, store: &str, to: &str, code: &str) -> Email {
    build(language, "sign_in_code", store, to, vec![("code", code.to_string())])
}

pub fn customer_sign_in_code(language: Language, store: &str, to: &str, code: &str) -> Email {
    build(language, "customer_sign_in_code", store, to, vec![("code", code.to_string())])
}

pub fn password_reset(language: Language, store: &str, to: &str, link: &str) -> Email {
    build(language, "password_reset", store, to, vec![("link", link.to_string())])
}

pub fn downloads_message(language: Language, store: &str, to: &str, order: &str, block: &str) -> Email {
    build(
        language,
        "downloads",
        store,
        to,
        vec![("order", order.to_string()), ("downloads", block.to_string())],
    )
}

/// What the customer has to do about a renewal: nothing with a saved card, else pay.
pub fn renewal_payment(language: Language, saved_card: bool) -> String {
    if saved_card {
        language.pick(
            "Vamos cobrar no cartão salvo um dia antes. Você não precisa fazer nada. Pedido:",
            "Cobraremos la tarjeta guardada un día antes. No necesita hacer nada. Pedido:",
            "We will charge your saved card a day before. There is nothing to do. Order:",
        )
    } else {
        language.pick(
            "Pague até essa data para não perder o acesso:",
            "Pague antes de esa fecha para no perder el acceso:",
            "Pay by that date to keep your access:",
        )
    }
    .to_string()
}

/// The day as people write it in each language.
pub fn format_day(language: Language, day: chrono::NaiveDate) -> String {
    let pattern = language.pick("%d/%m/%Y", "%d/%m/%Y", "%Y-%m-%d");
    day.format(pattern).to_string()
}

pub fn renewal_message(
    language: Language,
    store: &str,
    to: &str,
    vars: Vec<(&'static str, String)>,
) -> Email {
    build(language, "subscription.renewal", store, to, vars)
}

/// `kind`: `past_due`, `canceled` or `suspended`.
pub fn subscription_message(language: Language, store: &str, to: &str, kind: &str, plan: &str) -> Email {
    let key = match kind {
        "past_due" => "subscription.past_due",
        "suspended" => "subscription.suspended",
        _ => "subscription.canceled",
    };
    build(language, key, store, to, vec![("plan", plan.to_string())])
}

pub fn test_message(language: Language, store: &str, to: &str) -> Email {
    build(language, "test", store, to, Vec::new())
}

pub fn alert_digest(
    language: Language,
    store: &str,
    to: &str,
    alerts: &str,
    admin_link: &str,
) -> Email {
    let tpl = Tpl {
        key: ALERT_DIGEST.key,
        language,
        store: store.to_string(),
        vars: vec![
            ("alerts", alerts.to_string()),
            ("admin_link", admin_link.to_string()),
        ],
        extra: None,
        items: Vec::new(),
    };
    let i = index(language);
    let mut email = compose(&tpl, to, ALERT_DIGEST.subject[i], ALERT_DIGEST.body[i]);
    email.template = None;
    email
}

/// The `{items}` text: one line per product.
pub fn items_text(items: &[Item]) -> String {
    items
        .iter()
        .map(|i| format!("{} x {}: {}", i.quantity, i.name, i.price))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `{totals}` text. The discount and the installment fee only show when there is one.
pub fn totals_text(
    language: Language,
    currency: &str,
    subtotal: i64,
    shipping: i64,
    discount: i64,
    installment_fee: i64,
    total: i64,
) -> String {
    let line = |label: &str, cents: i64| format!("{label}: {}", format_amount(language, currency, cents));
    let mut lines = vec![
        line("Subtotal", subtotal),
        line(language.pick("Frete", "Envío", "Shipping"), shipping),
    ];
    if discount > 0 {
        lines.push(line(language.pick("Desconto", "Descuento", "Discount"), -discount));
    }
    if installment_fee > 0 {
        lines.push(line(
            language.pick("Juros do parcelamento", "Intereses de las cuotas", "Installment fee"),
            installment_fee,
        ));
    }
    lines.push(line("Total", total));
    lines.join("\n")
}

/// The `{address}` text with its label, or empty when there is no place to deliver to.
pub fn address_text(language: Language, address: &Value) -> String {
    let join = |keys: &[&str]| {
        keys.iter()
            .filter_map(|key| address.get(key).and_then(Value::as_str))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let zip = crate::services::checkout::extract_dest_zip(address).unwrap_or_default();
    let place = [join(&["street", "number", "complement"]), join(&["neighborhood", "city", "state"]), zip];
    if place.iter().all(String::is_empty) {
        return String::new();
    }
    let label = language.pick("Endereço de entrega:", "Dirección de entrega:", "Shipping address:");
    [label.to_string(), join(&["recipient_name", "phone"])]
        .into_iter()
        .chain(place)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `{payment_method}` text with its label, or empty when it is not known.
pub fn payment_text(language: Language, method: Option<&str>) -> String {
    let name = match method {
        Some("pix") => "Pix",
        Some("boleto") => "Boleto",
        Some("credit_card") => language.pick("Cartão de crédito", "Tarjeta de crédito", "Credit card"),
        _ => return String::new(),
    };
    let label = language.pick("Forma de pagamento", "Forma de pago", "Payment method");
    format!("{label}: {name}")
}

/// The number, key and links of an invoice, added after the text of the message.
pub fn invoice_text(language: Language, invoice: &InvoiceView) -> String {
    let mut lines = Vec::new();
    if let Some(number) = &invoice.number {
        let label = language.pick("Nota fiscal nº", "Factura n.º", "Invoice no.");
        let series = language.pick("série", "serie", "series");
        lines.push(match &invoice.series {
            Some(value) => format!("{label} {number}, {series} {value}"),
            None => format!("{label} {number}"),
        });
    }
    if let Some(key) = &invoice.access_key {
        let label = language.pick("Chave de acesso", "Clave de acceso", "Access key");
        lines.push(format!("{label}: {key}"));
    }
    if let Some(url) = &invoice.danfe_url {
        lines.push(format!("DANFE (PDF): {url}"));
    }
    if let Some(url) = &invoice.xml_url {
        lines.push(format!("XML: {url}"));
    }
    lines.join("\n")
}

/// `None` for statuses that do not deserve a message. `{items}` comes from `items`.
pub fn order_update(
    language: Language,
    store: &str,
    to: &str,
    status: &str,
    mut vars: Vec<(&'static str, String)>,
    items: Vec<Item>,
) -> Option<Email> {
    let key = match status {
        "pending_payment" => "order.pending_payment",
        "paid" => "order.paid",
        "shipped" => "order.shipped",
        "delivered" => "order.delivered",
        "canceled" => "order.canceled",
        "processing" => "order.processing",
        "returned" => "order.returned",
        "refunded" => "order.refunded",
        "invoiced" => "order.invoice",
        _ => return None,
    };
    vars.push(("items", items_text(&items)));
    let tpl = Tpl { key, language, store: store.to_string(), vars, extra: None, items };
    let (subject, body) = defaults(key, language)?;
    Some(compose(&tpl, to, subject, body))
}

/// Example products for the preview and the test send; only order messages have them.
pub fn sample_items(key: &str, language: Language, currency: &str) -> Vec<Item> {
    if !key.starts_with("order.") {
        return Vec::new();
    }
    let item = |name: &str, quantity, cents| Item {
        name: name.to_string(),
        quantity,
        price: format_amount(language, currency, cents),
        image: None,
    };
    vec![
        item(language.pick("Camiseta - M", "Camiseta - M", "T-shirt - M"), 1, 7990),
        item(language.pick("Caneca - Azul", "Taza - Azul", "Mug - Blue"), 2, 5000),
    ]
}

/// Example values for the preview and the test send.
pub fn sample_vars(key: &str, language: Language, currency: &str) -> Vec<(&'static str, String)> {
    template(key)
        .map(|t| {
            t.vars
                .iter()
                .map(|name| {
                    let value = match *name {
                        "order" => "OX-1042".to_string(),
                        "total" => format_amount(language, currency, 12990),
                        "refund" => format_amount(language, currency, 4990),
                        "items" => items_text(&sample_items(key, language, currency)),
                        "totals" => totals_text(language, currency, 12990, 1500, 1500, 0, 12990),
                        "address" => address_text(
                            language,
                            &serde_json::json!({
                                "recipient_name": "Maria Silva", "street": "Rua das Flores",
                                "number": "100", "neighborhood": "Centro", "city": "São Paulo",
                                "state": "SP", "zip": "01000-000",
                            }),
                        ),
                        "payment_method" => payment_text(language, Some("pix")),
                        "order_link" => "https://example.com/orders/1042".to_string(),
                        "plan" => "Plan".to_string(),
                        "amount" => format_amount(language, currency, 2990),
                        "date" => format_day(language, chrono::Utc::now().date_naive()),
                        "payment" => renewal_payment(language, false),
                        "code" => "123456".to_string(),
                        "link" => "https://example.com/reset?token=abc".to_string(),
                        "downloads" => "Ebook.pdf\nhttps://example.com/download/abc".to_string(),
                        _ => "…".to_string(),
                    };
                    (*name, value)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `1234` cents in `BRL` becomes `BRL 12.34` (`BRL 12,34` in Portuguese and Spanish).
pub fn format_amount(language: Language, currency: &str, cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let separator = language.pick(",", ",", ".");
    format!(
        "{currency} {sign}{}{separator}{:02}",
        cents / 100,
        cents % 100
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_renewal_notice_leaves_no_hole() {
        for language in [Language::Portuguese, Language::Spanish, Language::English] {
            let vars = sample_vars("subscription.renewal", language, "BRL");
            let email = renewal_message(language, "Loja", "a@b.co", vars);
            assert!(!email.subject.contains('{') && !email.body.contains('{'));
        }
    }

    fn update(language: Language, store: &str, status: &str) -> Option<Email> {
        let vars = vec![("order", "N1".to_string()), ("total", "BRL 1,00".to_string())];
        order_update(language, store, "a@b.co", status, vars, Vec::new())
    }

    #[test]
    fn formats_amounts_and_skips_unknown_statuses() {
        assert_eq!(
            format_amount(Language::Portuguese, "BRL", 1205),
            "BRL 12,05"
        );
        assert_eq!(format_amount(Language::English, "USD", 7), "USD 0.07");
        assert!(update(Language::English, "S", "unknown").is_none());
        let mail = update(Language::from_locale("pt-BR"), "S", "paid").unwrap();
        assert!(mail.body.contains("N1"));
        assert!(mail.subject.contains("N1") && mail.subject.ends_with("· S"));
    }

    #[test]
    fn every_default_only_uses_its_own_variables() {
        for t in TEMPLATES {
            for text in t.subject.iter().chain(t.body.iter()) {
                let mut rest = *text;
                while let Some(start) = rest.find('{') {
                    let end = rest[start..].find('}').expect("closed brace") + start;
                    let name = &rest[start + 1..end];
                    assert!(t.vars.contains(&name), "{} uses {{{name}}}", t.key);
                    rest = &rest[end + 1..];
                }
            }
        }
    }

    #[test]
    fn a_value_with_braces_is_not_replaced_again() {
        let vars = vec![("plan", "{total}".to_string()), ("total", "BRL 1".to_string())];
        assert_eq!(fill("{plan} / {total} / {nope}", &vars), "{total} / BRL 1 / {nope}");
    }

    #[test]
    fn empty_variables_leave_no_holes_or_labels() {
        let en = Language::English;
        // A digital order: the storefront sends only the name.
        assert_eq!(address_text(en, &serde_json::json!({"recipient_name": "Ana"})), "");
        assert_eq!(payment_text(en, None), "");
        assert!(!totals_text(en, "USD", 100, 0, 0, 0, 100).contains("Discount"));
        assert!(!totals_text(en, "USD", 100, 0, 0, 0, 100).contains("Installment fee"));
        assert!(totals_text(en, "USD", 100, 0, 10, 0, 90).contains("Discount: USD -0.10"));
        assert!(totals_text(en, "USD", 100, 0, 0, 5, 105).contains("Installment fee: USD 0.05"));
        let tpl = Tpl {
            key: "order.paid",
            language: en,
            store: "S".into(),
            vars: vec![("address", String::new()), ("payment_method", String::new()), ("items", "1 x A: 1".into())],
            extra: None,
            items: Vec::new(),
        };
        let mail = compose(&tpl, "a@b.co", "x", "{payment_method}\n\nHi\n\n{address}\n\n{payment_method}\n\n{items}\n\n{address}");
        assert_eq!(mail.body, "Hi\n\n1 x A: 1\n\nS\n");
    }

    #[test]
    fn extras_come_before_the_signature() {
        let mail = update(Language::English, "Shop", "shipped").unwrap();
        let mail = with_extra(mail, "Correios\nAB123".to_string());
        assert!(mail.body.contains("Correios\nAB123\n\nShop\n"));
    }

    #[test]
    fn alert_digest_is_internal_and_fills_all_languages() {
        assert!(template("admin.alert_digest").is_none());
        for language in [Language::Portuguese, Language::Spanish, Language::English] {
            let mail = alert_digest(
                language,
                "Loja",
                "admin@example.com",
                "- 2 items out of stock",
                "https://shop.example.com/admin/",
            );
            assert!(mail.template.is_none());
            assert!(!mail.subject.contains('{') && !mail.body.contains('{'));
            assert!(mail.body.contains("- 2 items out of stock"));
            assert!(mail.body.contains("https://shop.example.com/admin/"));
            assert!(mail.subject.ends_with("· Loja"));
        }
    }
}
