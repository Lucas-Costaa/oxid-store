//! Referência OpenAPI da API HTTP, montada a partir da tabela abaixo e dos tipos de entrada.
//! Um teste compara a tabela com as rotas registradas: rota nova sem linha aqui quebra o CI.

use schemars::{generate::SchemaSettings, JsonSchema, SchemaGenerator};
use serde_json::{json, Map, Value};

type SchemaFn = fn(&mut SchemaGenerator) -> Value;

#[derive(Clone, Copy)]
enum Auth {
    Public,
    Optional,
    Customer,
    Staff,
    Owner,
    Token,
    Signature,
}

#[derive(Clone, Copy)]
enum Body {
    None,
    Json(SchemaFn),
    Query(SchemaFn),
    Multipart,
    Object,
}

fn schema<T: JsonSchema>(generator: &mut SchemaGenerator) -> Value {
    generator.subschema_for::<T>().to_value()
}

#[rustfmt::skip]
const ENDPOINTS: &[(&str, &str, Auth, Body, &str)] = &[
    ("GET", "/api/v1/storefront/status", Auth::Public, Body::None, "Store status"),
    ("GET", "/api/v1/storefront/settings", Auth::Public, Body::None, "Public store settings"),
    ("POST", "/api/v1/storefront/auth/register", Auth::Public, Body::Json(schema::<crate::services::auth::RegisterInput>), "Create a customer account"),
    ("POST", "/api/v1/storefront/auth/login", Auth::Public, Body::Json(schema::<crate::services::auth::LoginInput>), "Customer sign-in"),
    ("POST", "/api/v1/storefront/auth/code/request", Auth::Public, Body::Json(schema::<crate::services::customer_login::RequestCodeInput>), "E-mail a sign-in code to a customer (when sign-in by code is on)"),
    ("POST", "/api/v1/storefront/auth/code/verify", Auth::Public, Body::Json(schema::<crate::services::customer_login::VerifyCodeInput>), "Customer sign-in with the e-mailed code; creates the account for a new address"),
    ("GET", "/api/v1/storefront/auth/google/start", Auth::Public, Body::Query(schema::<crate::controllers::storefront::auth::GoogleStartQuery>), "Begin sign-in with Google: requires binding (random, 32 to 128 URL-safe characters, kept by the theme in the browser); returns the Google address to send the browser to (or redirects with redirect=1)"),
    ("GET", "/api/v1/storefront/auth/google/callback", Auth::Public, Body::Query(schema::<crate::services::social_login::CallbackParams>), "Google's redirect URI: ends the sign-in and redirects to return_to with a login_code (or social_login_error)"),
    ("POST", "/api/v1/storefront/auth/exchange", Auth::Public, Body::Json(schema::<crate::services::social_login::ExchangeInput>), "Trade the single-use login_code of a social sign-in for the customer session; binding must be the one sent to start, otherwise the code is consumed and refused"),
    ("GET", "/api/v1/storefront/auth/me", Auth::Customer, Body::None, "Signed-in customer"),
    ("POST", "/api/v1/storefront/auth/password/forgot", Auth::Public, Body::Json(schema::<crate::services::password_reset::ForgotPasswordInput>), "Send a password reset e-mail"),
    ("POST", "/api/v1/storefront/auth/password/reset", Auth::Public, Body::Json(schema::<crate::services::password_reset::ResetPasswordInput>), "Set a new password with a reset token"),
    ("PATCH", "/api/v1/storefront/account/profile", Auth::Customer, Body::Json(schema::<crate::services::account::UpdateProfileInput>), "Update the profile"),
    ("POST", "/api/v1/storefront/account/password", Auth::Customer, Body::Json(schema::<crate::services::account::ChangePasswordInput>), "Change the password"),
    ("GET", "/api/v1/storefront/account/marketing", Auth::Customer, Body::None, "Read the marketing opt-in, with date and origin"),
    ("PUT", "/api/v1/storefront/account/marketing", Auth::Customer, Body::Json(schema::<crate::services::marketing::MarketingOptInInput>), "Turn the marketing opt-in on or off"),
    ("GET", "/api/v1/storefront/account/addresses", Auth::Customer, Body::None, "List addresses"),
    ("POST", "/api/v1/storefront/account/addresses", Auth::Customer, Body::Json(schema::<crate::services::account::AddressInput>), "Add an address"),
    ("PUT", "/api/v1/storefront/account/addresses/{id}", Auth::Customer, Body::Json(schema::<crate::services::account::AddressInput>), "Replace an address"),
    ("DELETE", "/api/v1/storefront/account/addresses/{id}", Auth::Customer, Body::None, "Delete an address"),
    ("POST", "/api/v1/storefront/account/addresses/{id}/default", Auth::Customer, Body::None, "Make an address the default"),
    ("GET", "/api/v1/storefront/pages/{slug}", Auth::Public, Body::None, "Legal page"),
    ("POST", "/api/v1/storefront/privacy/consent", Auth::Optional, Body::Json(schema::<crate::services::privacy::ConsentInput>), "Record a cookie choice"),
    ("GET", "/api/v1/storefront/account/export", Auth::Customer, Body::None, "Download the customer's data"),
    ("POST", "/api/v1/storefront/account/delete", Auth::Customer, Body::Json(schema::<crate::services::privacy::DeleteAccountInput>), "Delete the account"),
    ("GET", "/api/v1/storefront/orders/{id}/after-sales", Auth::Customer, Body::None, "Shipments, returns and refunds of an order"),
    ("POST", "/api/v1/storefront/orders/{id}/returns", Auth::Customer, Body::Json(schema::<crate::services::after_sales::ReturnInput>), "Request a return"),
    ("POST", "/api/v1/storefront/returns/{id}/cancel", Auth::Customer, Body::None, "Cancel a return request"),
    ("GET", "/api/v1/storefront/collections", Auth::Public, Body::None, "List collections"),
    ("GET", "/api/v1/storefront/manufacturers", Auth::Public, Body::None, "List manufacturers"),
    ("GET", "/api/v1/storefront/products", Auth::Public, Body::Query(schema::<crate::services::catalog::ListProductsFilter>), "Search active products"),
    ("GET", "/api/v1/storefront/products/{slug}", Auth::Public, Body::None, "Product by slug (a `preview` token from the Admin shows a draft)"),
    ("POST", "/api/v1/storefront/carts", Auth::Optional, Body::None, "Create a cart"),
    ("GET", "/api/v1/storefront/carts/{id}", Auth::Public, Body::None, "Get a cart"),
    ("POST", "/api/v1/storefront/carts/{id}/items", Auth::Public, Body::Json(schema::<crate::services::cart::AddCartItemInput>), "Add an item"),
    ("PATCH", "/api/v1/storefront/carts/{id}/items/{item_id}", Auth::Public, Body::Json(schema::<crate::services::cart::UpdateCartItemInput>), "Change a quantity"),
    ("DELETE", "/api/v1/storefront/carts/{id}/items/{item_id}", Auth::Public, Body::None, "Remove an item"),
    ("POST", "/api/v1/storefront/carts/{id}/attach", Auth::Customer, Body::None, "Attach a cart to the customer"),
    ("POST", "/api/v1/storefront/carts/{id}/coupon", Auth::Public, Body::Json(schema::<crate::services::cart::ApplyCouponInput>), "Apply a coupon"),
    ("DELETE", "/api/v1/storefront/carts/{id}/coupon", Auth::Public, Body::None, "Remove the coupon"),
    ("POST", "/api/v1/storefront/checkout", Auth::Optional, Body::Json(schema::<crate::services::checkout::CheckoutInput>), "Place an order from a cart"),
    ("GET", "/api/v1/storefront/payment-methods", Auth::Public, Body::None, "Payment methods"),
    ("GET", "/api/v1/storefront/installments", Auth::Public, Body::Query(schema::<crate::controllers::storefront::checkout::InstallmentQuoteQuery>), "Card installment options for an amount in cents, with the fee and the value of each installment"),
    ("GET", "/api/v1/storefront/orders/{id}/installments", Auth::Customer, Body::None, "Card installment options for an order of the customer"),
    ("POST", "/api/v1/storefront/shipping/rates", Auth::Public, Body::Json(schema::<crate::plugins::manager::ShippingRatesInput>), "Quote shipping"),
    ("GET", "/api/v1/storefront/address/{zip}", Auth::Public, Body::None, "Look up an address by ZIP"),
    ("GET", "/api/v1/storefront/orders", Auth::Customer, Body::Query(schema::<crate::services::checkout::ListOrdersFilter>), "The customer's orders"),
    ("GET", "/api/v1/storefront/orders/{id}", Auth::Customer, Body::None, "One order"),
    ("POST", "/api/v1/storefront/orders/{id}/pay", Auth::Customer, Body::Json(schema::<crate::services::checkout::PayOrderInput>), "Pay an order; the body is optional and carries a card only for a plugin with its own card form, and the number of installments for a card payment"),
    ("POST", "/api/v1/storefront/orders/{id}/cancel", Auth::Customer, Body::None, "Cancel an order awaiting payment, or a paid one not yet in preparation (refunded)"),
    ("POST", "/api/v1/storefront/orders/{id}/received", Auth::Customer, Body::None, "Confirm that an order arrived"),
    ("GET", "/api/v1/storefront/orders/{id}/downloads", Auth::Customer, Body::None, "Downloads of a digital order, with signed links"),
    ("GET", "/api/v1/storefront/downloads/{grant_id}", Auth::Public, Body::None, "Download a file with a signed link (query: exp, sig)"),
    ("GET", "/api/v1/admin/orders/{id}/downloads", Auth::Staff, Body::None, "Downloads of a digital order"),
    ("POST", "/api/v1/admin/orders/{id}/downloads/send", Auth::Staff, Body::None, "E-mail the download links of an order again"),
    ("POST", "/api/v1/admin/orders/{id}/downloads/{grant_id}/reset", Auth::Staff, Body::None, "Give a file's download count back"),
    ("POST", "/api/v1/admin/orders/{id}/downloads/{grant_id}/revoke", Auth::Staff, Body::None, "Close access to a file"),
    ("POST", "/api/v1/admin/orders/{id}/downloads/{grant_id}/restore", Auth::Staff, Body::None, "Reopen access to a file"),
    ("GET", "/api/v1/storefront/subscription-plans", Auth::Public, Body::None, "Subscription plans on sale"),
    ("GET", "/api/v1/storefront/subscriptions", Auth::Customer, Body::None, "The customer's subscriptions"),
    ("POST", "/api/v1/storefront/subscriptions", Auth::Customer, Body::Json(schema::<crate::controllers::storefront::subscriptions::SubscribeInput>), "Subscribe to a plan; returns the order of the first payment"),
    ("POST", "/api/v1/storefront/subscriptions/{id}", Auth::Customer, Body::Json(schema::<crate::controllers::storefront::subscriptions::ActionInput>), "Pause, resume or cancel a subscription"),
    ("GET", "/api/v1/admin/subscription-plans", Auth::Staff, Body::None, "Subscription plans"),
    ("POST", "/api/v1/admin/subscription-plans", Auth::Staff, Body::Json(schema::<crate::services::subscriptions::PlanInput>), "Create a subscription plan"),
    ("PATCH", "/api/v1/admin/subscription-plans/{id}", Auth::Staff, Body::Json(schema::<crate::services::subscriptions::PlanUpdate>), "Rename, reprice or switch a plan off"),
    ("GET", "/api/v1/admin/subscriptions", Auth::Staff, Body::Query(schema::<crate::controllers::admin::subscriptions::ListQuery>), "List subscriptions"),
    ("POST", "/api/v1/admin/subscriptions/{id}", Auth::Staff, Body::Json(schema::<crate::controllers::admin::subscriptions::ActionInput>), "Pause, resume or cancel a subscription"),
    ("GET", "/api/v1/storefront/orders/{id}/messages", Auth::Customer, Body::None, "Order messages"),
    ("POST", "/api/v1/storefront/orders/{id}/messages", Auth::Customer, Body::Json(schema::<crate::services::order_messages::NewMessageInput>), "Send a message about an order"),
    ("POST", "/api/v1/webhooks/plugins/{slug}", Auth::Signature, Body::None, "Webhook received on behalf of a plugin"),
    ("GET", "/api/v1/webhooks/plugins/{slug}", Auth::Public, Body::None, "OAuth return of an integration plugin that declares oauth_callback"),
    ("GET", "/api/v1/admin/status", Auth::Public, Body::None, "Admin API status"),
    ("POST", "/api/v1/admin/auth/login", Auth::Public, Body::Json(schema::<crate::services::admin_login::AdminLoginInput>), "Admin sign-in, may ask for an e-mailed code"),
    ("POST", "/api/v1/admin/auth/verify", Auth::Public, Body::Json(schema::<crate::services::admin_login::VerifyCodeInput>), "Confirm the sign-in code"),
    ("GET", "/api/v1/admin/auth/me", Auth::Staff, Body::None, "Signed-in team member"),
    ("GET", "/api/v1/admin/auth/security", Auth::Staff, Body::None, "Sign-in protection status"),
    ("GET", "/api/v1/admin/auth/devices", Auth::Staff, Body::None, "Remembered devices"),
    ("DELETE", "/api/v1/admin/auth/devices/{id}", Auth::Staff, Body::None, "Forget a device"),
    ("POST", "/api/v1/admin/auth/password", Auth::Staff, Body::Json(schema::<crate::services::team::OwnPasswordInput>), "Change your own password"),
    ("GET", "/api/v1/admin/ai/status", Auth::Owner, Body::None, "Which AI provider answers the chat"),
    ("POST", "/api/v1/admin/ai/chat", Auth::Owner, Body::Json(schema::<crate::services::ai_chat::ChatRequest>), "Send a message to the AI chat, or decide on its actions"),
    ("GET", "/api/v1/admin/team", Auth::Owner, Body::None, "List team members"),
    ("POST", "/api/v1/admin/team", Auth::Owner, Body::Json(schema::<crate::services::team::NewMemberInput>), "Add a team member"),
    ("PATCH", "/api/v1/admin/team/{id}", Auth::Owner, Body::Json(schema::<crate::services::team::UpdateMemberInput>), "Change a member's name, role, access or password"),
    ("GET", "/api/v1/admin/email/settings", Auth::Owner, Body::None, "E-mail settings"),
    ("PUT", "/api/v1/admin/email/settings", Auth::Owner, Body::Json(schema::<crate::services::mail::UpdateEmailSettingsInput>), "Update e-mail settings"),
    ("GET", "/api/v1/admin/social-login/{provider}", Auth::Owner, Body::None, "Sign-in with Google settings (the client secret is never returned)"),
    ("PUT", "/api/v1/admin/social-login/{provider}", Auth::Owner, Body::Json(schema::<crate::services::social_login::UpdateSocialLoginInput>), "Save sign-in with Google settings (the client secret is write-only)"),
    ("POST", "/api/v1/admin/email/test", Auth::Owner, Body::Json(schema::<crate::controllers::admin::email::TestEmailInput>), "Send a test e-mail"),
    ("GET", "/api/v1/admin/email-templates", Auth::Owner, Body::None, "E-mail messages and their wording"),
    ("PUT", "/api/v1/admin/email-templates/{key}", Auth::Owner, Body::Json(schema::<crate::controllers::admin::email_templates::SaveInput>), "Replace the wording of an e-mail"),
    ("DELETE", "/api/v1/admin/email-templates/{key}", Auth::Owner, Body::None, "Go back to the built-in wording"),
    ("PUT", "/api/v1/admin/email-templates/{key}/enabled", Auth::Owner, Body::Json(schema::<crate::controllers::admin::email_templates::EnabledInput>), "Switch an e-mail on or off"),
    ("POST", "/api/v1/admin/email-templates/{key}/preview", Auth::Owner, Body::Json(schema::<crate::services::email_templates::DraftInput>), "Preview an e-mail with sample values"),
    ("POST", "/api/v1/admin/email-templates/{key}/test", Auth::Owner, Body::Json(schema::<crate::services::email_templates::DraftInput>), "Send a sample of an e-mail"),
    ("GET", "/api/v1/admin/audit-logs", Auth::Owner, Body::Query(schema::<crate::services::audit::ListAuditLogsFilter>), "Audit log"),
    ("GET", "/api/v1/admin/variants/{variant_id}/stock-history", Auth::Owner, Body::Query(schema::<crate::services::audit::StockHistoryFilter>), "Stock history of a variant"),
    ("GET", "/api/v1/admin/products", Auth::Staff, Body::Query(schema::<crate::services::catalog::ListProductsFilter>), "List products"),
    ("POST", "/api/v1/admin/products", Auth::Staff, Body::Json(schema::<crate::services::catalog::CreateProductInput>), "Create a product"),
    ("GET", "/api/v1/admin/products/{id}", Auth::Staff, Body::None, "One product"),
    ("PUT", "/api/v1/admin/products/{id}", Auth::Staff, Body::Json(schema::<crate::services::catalog::UpdateProductInput>), "Update a product"),
    ("DELETE", "/api/v1/admin/products/{id}", Auth::Staff, Body::None, "Delete a product"),
    ("POST", "/api/v1/admin/products/{id}/preview-link", Auth::Staff, Body::None, "One-hour link to see a product in the store, even as a draft"),
    ("POST", "/api/v1/admin/products/{id}/variants", Auth::Staff, Body::Json(schema::<crate::services::catalog::CreateVariantInput>), "Add a variant"),
    ("PUT", "/api/v1/admin/products/{id}/variants/{variant_id}", Auth::Staff, Body::Json(schema::<crate::services::catalog::UpdateVariantInput>), "Update a variant"),
    ("DELETE", "/api/v1/admin/products/{id}/variants/{variant_id}", Auth::Staff, Body::None, "Delete a variant"),
    ("GET", "/api/v1/admin/products/{id}/files", Auth::Staff, Body::None, "Files sold with a digital product"),
    ("POST", "/api/v1/admin/products/{id}/files", Auth::Staff, Body::Multipart, "Upload a file for a digital product"),
    ("DELETE", "/api/v1/admin/products/{id}/files/{file_id}", Auth::Staff, Body::None, "Delete a file of a digital product"),
    ("GET", "/api/v1/admin/products/{id}/license-keys", Auth::Staff, Body::None, "License key pool counts for a digital product"),
    ("POST", "/api/v1/admin/products/{id}/license-keys", Auth::Staff, Body::Json(schema::<crate::services::license_keys::AddKeysInput>), "Add license keys to a digital product pool"),
    ("POST", "/api/v1/admin/products/{id}/images", Auth::Staff, Body::Multipart, "Upload a product image"),
    ("POST", "/api/v1/admin/products/{id}/images/attach", Auth::Staff, Body::Json(schema::<crate::controllers::admin::products::AttachMediaInput>), "Attach a library image"),
    ("PUT", "/api/v1/admin/products/{id}/images/reorder", Auth::Staff, Body::Json(schema::<crate::controllers::admin::products::ReorderImagesInput>), "Reorder images"),
    ("DELETE", "/api/v1/admin/products/{id}/images/{image_id}", Auth::Staff, Body::None, "Remove an image"),
    ("GET", "/api/v1/admin/collections", Auth::Staff, Body::None, "List collections"),
    ("POST", "/api/v1/admin/collections", Auth::Staff, Body::Json(schema::<crate::services::collections::CreateCollectionInput>), "Create a collection"),
    ("PUT", "/api/v1/admin/collections/{id}", Auth::Staff, Body::Json(schema::<crate::services::collections::UpdateCollectionInput>), "Update a collection"),
    ("DELETE", "/api/v1/admin/collections/{id}", Auth::Staff, Body::None, "Delete a collection"),
    ("GET", "/api/v1/admin/manufacturers", Auth::Staff, Body::Query(schema::<crate::services::manufacturers::ListManufacturersFilter>), "List manufacturers"),
    ("POST", "/api/v1/admin/manufacturers", Auth::Staff, Body::Json(schema::<crate::services::manufacturers::CreateManufacturerInput>), "Create a manufacturer"),
    ("GET", "/api/v1/admin/manufacturers/{id}", Auth::Staff, Body::None, "One manufacturer"),
    ("PUT", "/api/v1/admin/manufacturers/{id}", Auth::Staff, Body::Json(schema::<crate::services::manufacturers::UpdateManufacturerInput>), "Update a manufacturer"),
    ("DELETE", "/api/v1/admin/manufacturers/{id}", Auth::Staff, Body::None, "Delete a manufacturer"),
    ("GET", "/api/v1/admin/customers", Auth::Staff, Body::Query(schema::<crate::services::customers::ListCustomersFilter>), "List customers"),
    ("GET", "/api/v1/admin/customers/{id}", Auth::Staff, Body::None, "One customer with orders"),
    ("PATCH", "/api/v1/admin/customers/{id}", Auth::Staff, Body::Json(schema::<crate::services::customers::UpdateCustomerInput>), "Update a customer"),
    ("PATCH", "/api/v1/admin/customers/{id}/toggle", Auth::Staff, Body::Json(schema::<crate::services::customers::ToggleCustomerInput>), "Enable or block a customer"),
    ("GET", "/api/v1/admin/customers/{id}/panels", Auth::Staff, Body::None, "Panels that active plugins draw on the customer screen"),
    ("GET", "/api/v1/admin/customers/{id}/export", Auth::Owner, Body::None, "Export a customer's data"),
    ("POST", "/api/v1/admin/customers/{id}/anonymize", Auth::Owner, Body::None, "Anonymize a customer"),
    ("GET", "/api/v1/admin/pages", Auth::Staff, Body::None, "Legal pages"),
    ("PUT", "/api/v1/admin/pages/{slug}", Auth::Owner, Body::Json(schema::<crate::services::privacy::LegalPageInput>), "Save a legal page"),
    ("GET", "/api/v1/admin/orders/{id}/after-sales", Auth::Staff, Body::None, "Shipments, returns and refunds of an order"),
    ("POST", "/api/v1/admin/orders/{id}/shipments", Auth::Staff, Body::Json(schema::<crate::services::after_sales::ShipmentInput>), "Add a shipment"),
    ("PATCH", "/api/v1/admin/shipments/{id}", Auth::Staff, Body::Json(schema::<crate::services::after_sales::ShipmentInput>), "Update a shipment"),
    ("GET", "/api/v1/admin/returns", Auth::Staff, Body::Query(schema::<crate::controllers::admin::after_sales::ReturnFilter>), "List returns"),
    ("POST", "/api/v1/admin/orders/{id}/returns", Auth::Staff, Body::Json(schema::<crate::services::after_sales::ReturnInput>), "Open a return"),
    ("PATCH", "/api/v1/admin/returns/{id}", Auth::Staff, Body::Json(schema::<crate::services::after_sales::UpdateReturnInput>), "Update a return"),
    ("POST", "/api/v1/admin/orders/{id}/refunds", Auth::Owner, Body::Json(schema::<crate::services::after_sales::RefundInput>), "Refund an order"),
    ("PATCH", "/api/v1/admin/refunds/{id}", Auth::Owner, Body::Json(schema::<crate::services::after_sales::UpdateRefundInput>), "Update a refund"),
    ("GET", "/api/v1/admin/plugin-jobs/{slug}", Auth::Staff, Body::None, "Recent jobs of an integration plugin"),
    ("GET", "/api/v1/admin/imports", Auth::Staff, Body::None, "Recent catalog imports"),
    ("GET", "/api/v1/admin/imports/{id}", Auth::Staff, Body::Query(schema::<crate::controllers::admin::imports::ViewQuery>), "Preview or result of an import"),
    ("POST", "/api/v1/admin/imports/{id}/apply", Auth::Owner, Body::Json(schema::<crate::controllers::admin::imports::ApplyBody>), "Apply a previewed import"),
    ("POST", "/api/v1/admin/imports/{id}/revert", Auth::Owner, Body::None, "Undo an import"),
    ("GET", "/api/v1/admin/catalog-health", Auth::Staff, Body::None, "What is missing or odd in the catalog"),
    ("GET", "/api/v1/admin/discounts", Auth::Staff, Body::None, "List coupons"),
    ("POST", "/api/v1/admin/discounts", Auth::Staff, Body::Json(schema::<crate::services::discounts::CreateDiscountInput>), "Create a coupon"),
    ("PUT", "/api/v1/admin/discounts/{id}", Auth::Staff, Body::Json(schema::<crate::services::discounts::UpdateDiscountInput>), "Update a coupon"),
    ("PATCH", "/api/v1/admin/discounts/{id}/toggle", Auth::Staff, Body::Json(schema::<crate::services::discounts::ToggleDiscountInput>), "Enable or disable a coupon"),
    ("DELETE", "/api/v1/admin/discounts/{id}", Auth::Staff, Body::None, "Delete a coupon"),
    ("GET", "/api/v1/admin/media", Auth::Staff, Body::Query(schema::<crate::services::media::ListMediaFilter>), "Media library"),
    ("POST", "/api/v1/admin/media/upload", Auth::Staff, Body::Multipart, "Upload to the media library"),
    ("DELETE", "/api/v1/admin/media/{id}", Auth::Staff, Body::None, "Delete a file"),
    ("GET", "/api/v1/admin/dashboard", Auth::Staff, Body::None, "Dashboard numbers"),
    ("GET", "/api/v1/admin/dashboard/sales", Auth::Staff, Body::Query(schema::<crate::services::reports::ReportQuery>), "Sales of a period, compared with the one before"),
    ("GET", "/api/v1/admin/dashboard/health", Auth::Staff, Body::None, "Alerts and stock to restock"),
    ("POST", "/api/v1/admin/dashboard/alerts/dismiss", Auth::Staff, Body::Json(schema::<crate::services::reports::DismissInput>), "Hide an alert until something new joins it"),
    ("GET", "/api/v1/admin/orders", Auth::Staff, Body::Query(schema::<crate::services::checkout::ListOrdersFilter>), "List orders"),
    ("GET", "/api/v1/admin/orders/counts", Auth::Staff, Body::None, "Orders per status"),
    ("GET", "/api/v1/admin/orders/{id}", Auth::Staff, Body::None, "One order"),
    ("PATCH", "/api/v1/admin/orders/{id}", Auth::Staff, Body::Json(schema::<crate::services::checkout::UpdateOrderInput>), "Update order data"),
    ("PUT", "/api/v1/admin/orders/{id}/invoice", Auth::Staff, Body::Json(schema::<crate::services::invoices::InvoiceInput>), "Record the invoice an ERP issued for the order"),
    ("PATCH", "/api/v1/admin/orders/{id}/status", Auth::Staff, Body::Json(schema::<crate::services::checkout::UpdateOrderStatusInput>), "Change the order status"),
    ("GET", "/api/v1/admin/orders/{id}/messages", Auth::Staff, Body::None, "Order messages"),
    ("POST", "/api/v1/admin/orders/{id}/messages", Auth::Staff, Body::Json(schema::<crate::services::order_messages::NewMessageInput>), "Reply to the customer"),
    ("POST", "/api/v1/admin/orders/{id}/messages/resolve", Auth::Staff, Body::Json(schema::<crate::services::order_messages::ResolveInput>), "Mark a conversation resolved or open"),
    ("GET", "/api/v1/admin/messages", Auth::Staff, Body::Query(schema::<crate::services::order_messages::ListConversationsFilter>), "Conversations"),
    ("GET", "/api/v1/admin/plugins", Auth::Staff, Body::None, "Installed plugins"),
    ("POST", "/api/v1/admin/plugins/inspect", Auth::Owner, Body::Multipart, "Inspect a plugin package"),
    ("POST", "/api/v1/admin/plugins/upload", Auth::Owner, Body::Multipart, "Install or update a plugin"),
    ("GET", "/api/v1/admin/plugins/{slug}", Auth::Staff, Body::None, "One plugin"),
    ("DELETE", "/api/v1/admin/plugins/{slug}", Auth::Owner, Body::None, "Uninstall a plugin"),
    ("PATCH", "/api/v1/admin/plugins/{slug}/toggle", Auth::Owner, Body::Json(schema::<crate::plugins::manager::TogglePluginInput>), "Enable or disable a plugin"),
    ("PUT", "/api/v1/admin/plugins/{slug}/config", Auth::Owner, Body::Object, "Save plugin settings"),
    ("POST", "/api/v1/admin/plugins/{slug}/test", Auth::Owner, Body::Object, "Run a plugin test"),
    ("GET", "/api/v1/admin/plugins/{slug}/versions", Auth::Staff, Body::None, "Plugin versions"),
    ("GET", "/api/v1/admin/plugins/{slug}/outbound", Auth::Staff, Body::None, "Outbound requests made by a plugin"),
    ("POST", "/api/v1/admin/plugins/{slug}/versions/{version}/activate", Auth::Owner, Body::Query(schema::<crate::controllers::admin::plugins::ActivateQuery>), "Activate a plugin version"),
    ("GET", "/api/v1/admin/storefront/theme", Auth::Staff, Body::None, "Active theme"),
    ("DELETE", "/api/v1/admin/storefront/theme", Auth::Owner, Body::None, "Back to the bundled theme"),
    ("POST", "/api/v1/admin/storefront/theme/upload", Auth::Owner, Body::Multipart, "Upload a theme"),
    ("GET", "/api/v1/admin/storefront/theme/versions", Auth::Staff, Body::None, "Theme versions"),
    ("POST", "/api/v1/admin/storefront/theme/versions/{slug}/{version}/activate", Auth::Owner, Body::None, "Activate a theme version"),
    ("GET", "/api/v1/admin/system/update-check", Auth::Staff, Body::None, "Check for a new release"),
    ("POST", "/api/v1/admin/system/update-trigger", Auth::Owner, Body::None, "Start an update"),
    ("GET", "/api/v1/admin/settings", Auth::Staff, Body::None, "Store settings"),
    ("PUT", "/api/v1/admin/settings", Auth::Owner, Body::Json(schema::<crate::services::store_settings::UpdateStoreSettingsInput>), "Update store settings"),
    ("GET", "/api/v1/admin/webhooks", Auth::Owner, Body::None, "List webhooks"),
    ("POST", "/api/v1/admin/webhooks", Auth::Owner, Body::Json(schema::<crate::services::webhooks::CreateWebhookInput>), "Create a webhook"),
    ("GET", "/api/v1/admin/webhooks/events", Auth::Owner, Body::None, "Events a webhook can subscribe to"),
    ("GET", "/api/v1/admin/webhooks/deliveries", Auth::Owner, Body::Query(schema::<crate::services::webhooks::ListDeliveriesFilter>), "Deliveries"),
    ("POST", "/api/v1/admin/webhooks/deliveries/{delivery_id}/redeliver", Auth::Owner, Body::None, "Send a delivery again"),
    ("GET", "/api/v1/admin/webhooks/{id}", Auth::Owner, Body::None, "One webhook"),
    ("PATCH", "/api/v1/admin/webhooks/{id}", Auth::Owner, Body::Json(schema::<crate::services::webhooks::UpdateWebhookInput>), "Update a webhook"),
    ("DELETE", "/api/v1/admin/webhooks/{id}", Auth::Owner, Body::None, "Delete a webhook"),
    ("POST", "/api/v1/admin/webhooks/{id}/rotate-secret", Auth::Owner, Body::None, "Replace the signing secret"),
    ("POST", "/api/v1/admin/webhooks/{id}/test", Auth::Owner, Body::None, "Send a test delivery"),
    ("GET", "/api/v1/admin/webhooks/{id}/deliveries", Auth::Owner, Body::Query(schema::<crate::services::webhooks::ListDeliveriesFilter>), "Deliveries of a webhook"),
    ("GET", "/api/v1/admin/ai/tokens", Auth::Owner, Body::None, "AI (MCP) tokens"),
    ("POST", "/api/v1/admin/ai/tokens", Auth::Owner, Body::Json(schema::<crate::services::api_tokens::CreateApiTokenInput>), "Create an AI token"),
    ("DELETE", "/api/v1/admin/ai/tokens/{id}", Auth::Owner, Body::None, "Revoke an AI token"),
    ("POST", "/api/v1/mcp", Auth::Token, Body::Json(schema::<crate::controllers::admin::mcp::JsonRpcRequest>), "Model Context Protocol endpoint (JSON-RPC 2.0)"),
    ("POST", "/api/v1/mcp/media", Auth::Token, Body::Multipart, "Upload an image as an AI client"),
    ("GET", "/api/openapi.json", Auth::Public, Body::None, "This document"),
    ("GET", "/api/v1/storefront/products/{slug}/reviews", Auth::Public, Body::Query(schema::<crate::services::reviews::PublicReviewsQuery>), "Approved reviews of a product with the rating summary (average, count, histogram); 404 while reviews are off"),
    ("GET", "/api/v1/storefront/products/{slug}/reviews/eligibility", Auth::Customer, Body::None, "Whether the signed-in customer can review the product (bought it, reviews on) and their own review"),
    ("POST", "/api/v1/storefront/products/{slug}/reviews", Auth::Customer, Body::Json(schema::<crate::services::reviews::CreateReviewInput>), "Review a product the customer bought (403 otherwise, 409 if already reviewed); starts pending"),
    ("PATCH", "/api/v1/storefront/reviews/{id}", Auth::Customer, Body::Json(schema::<crate::services::reviews::UpdateReviewInput>), "Edit the customer's own review; it goes back to pending"),
    ("DELETE", "/api/v1/storefront/reviews/{id}", Auth::Customer, Body::None, "Delete the customer's own review and its photos"),
    ("POST", "/api/v1/storefront/reviews/{id}/images", Auth::Customer, Body::Multipart, "Add a photo (JPEG, PNG, WebP or GIF, up to 5 MB, at most 3 per review) to the customer's own review"),
    ("DELETE", "/api/v1/storefront/reviews/{id}/images/{image_id}", Auth::Customer, Body::None, "Remove a photo from the customer's own review"),
    ("GET", "/api/v1/admin/reviews", Auth::Staff, Body::Query(schema::<crate::services::reviews::ListReviewsFilter>), "List reviews, pending first, with counts per status"),
    ("GET", "/api/v1/admin/reviews/{id}", Auth::Staff, Body::None, "One review"),
    ("POST", "/api/v1/admin/reviews/{id}/moderate", Auth::Staff, Body::Json(schema::<crate::services::reviews::ModerateReviewInput>), "Approve or reject a review"),
    ("POST", "/api/v1/admin/reviews/{id}/reply", Auth::Staff, Body::Json(schema::<crate::services::reviews::ReplyReviewInput>), "Set or clear the store's public reply to a review"),
    ("DELETE", "/api/v1/admin/reviews/{id}", Auth::Staff, Body::None, "Delete a review and its photos"),
];

fn path_params(path: &str) -> Vec<Value> {
    path.split('/')
        .filter_map(|part| part.strip_prefix('{')?.strip_suffix('}'))
        .map(|name| json!({ "name": name, "in": "path", "required": true, "schema": { "type": "string" } }))
        .collect()
}

fn query_params(schema: &Value, schemas: &Map<String, Value>) -> Vec<Value> {
    // O gerador devolve uma referência; os campos estão na definição.
    let definition = schema["$ref"]
        .as_str()
        .and_then(|r| r.rsplit('/').next())
        .and_then(|name| schemas.get(name))
        .unwrap_or(schema);
    definition["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, field)| json!({ "name": name, "in": "query", "required": false, "schema": field }))
        .collect()
}

/// Chave temporária com o tipo da query de uma operação.
const QUERY: &str = "x-query";

fn operation(
    method: &str,
    path: &str,
    auth: Auth,
    body: Body,
    summary: &str,
    generator: &mut SchemaGenerator,
) -> Value {
    let (security, note) = match auth {
        Auth::Public => (json!([]), "No sign-in."),
        Auth::Optional => (
            json!([{}, { "customer": [] }]),
            "Customer sign-in is optional.",
        ),
        Auth::Customer => (json!([{ "customer": [] }]), "Needs a customer token."),
        Auth::Staff => (
            json!([{ "admin": [] }]),
            "Needs an Admin token (admin or operator).",
        ),
        Auth::Owner => (
            json!([{ "admin": [] }]),
            "Needs an Admin token with the admin role.",
        ),
        Auth::Token => (
            json!([{ "mcp": [] }]),
            "Needs an AI token; its scopes limit what it can do.",
        ),
        Auth::Signature => (json!([]), "The plugin verifies the sender."),
    };
    let tag = match path.split('/').nth(3) {
        Some("admin") => "Admin",
        Some("storefront") => "Storefront",
        Some("mcp") => "AI (MCP)",
        Some("webhooks") => "Webhooks",
        _ => "Reference",
    };
    let id: String = format!("{method}{}", path.trim_start_matches("/api/v1"))
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let parameters = path_params(path);
    let mut op = Map::new();
    op.insert("operationId".to_string(), json!(id));
    op.insert("tags".to_string(), json!([tag]));
    op.insert("summary".to_string(), json!(summary));
    op.insert("description".to_string(), json!(note));
    op.insert("security".to_string(), security);
    let content = |kind: &str, schema: Value| json!({ "required": true, "content": { kind: { "schema": schema } } });
    match body {
        Body::None => {}
        Body::Json(f) => {
            op.insert(
                "requestBody".to_string(),
                content("application/json", f(generator)),
            );
        }
        Body::Object => {
            op.insert(
                "requestBody".to_string(),
                content("application/json", json!({ "type": "object" })),
            );
        }
        Body::Multipart => {
            let form = json!({ "type": "object", "properties": { "file": { "type": "string", "format": "binary" } } });
            op.insert(
                "requestBody".to_string(),
                content("multipart/form-data", form),
            );
        }
        // Os campos só entram no fim, quando as definições já estão no formato 3.0.
        Body::Query(f) => {
            op.insert(QUERY.to_string(), f(generator));
        }
    }
    if !parameters.is_empty() {
        op.insert("parameters".to_string(), json!(parameters));
    }
    op.insert(
        "responses".to_string(),
        json!({
            "200": { "description": "Success, JSON body" },
            "default": { "description": "Error", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
        }),
    );
    Value::Object(op)
}

pub fn document() -> Value {
    let mut generator = SchemaSettings::openapi3().into_generator();
    let mut paths: Map<String, Value> = Map::new();
    for (method, path, auth, body, summary) in ENDPOINTS {
        let op = operation(method, path, *auth, *body, summary, &mut generator);
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| json!({}));
        entry[method.to_lowercase()] = op;
    }
    let mut schemas: Map<String, Value> = generator.take_definitions(true);
    schemas.insert(
        "Error".to_string(),
        json!({ "type": "object", "properties": { "error": { "type": "string" }, "description": { "type": "string" } } }),
    );
    for operation in paths.values_mut().filter_map(Value::as_object_mut) {
        for op in operation.values_mut().filter_map(Value::as_object_mut) {
            let Some(query) = op.remove(QUERY) else {
                continue;
            };
            let found = query_params(&query, &schemas);
            if let Value::Array(list) = op.entry("parameters").or_insert_with(|| json!([])) {
                list.extend(found);
            }
        }
    }
    let bearer = |text: &str| json!({ "type": "http", "scheme": "bearer", "description": text });
    json!({
        "openapi": "3.0.3",
        "info": {
            "title": "OxidStore API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Money is always in integer cents. Request bodies are described here; response bodies are not yet.",
        },
        "paths": paths,
        "components": {
            "schemas": schemas,
            "securitySchemes": {
                "customer": bearer("Token from the storefront sign-in"),
                "admin": bearer("Token from the Admin sign-in"),
                "mcp": bearer("AI token created in the Admin (oxid_mcp_...)"),
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_api_route_is_documented() {
        let routes: BTreeSet<(String, String)> = crate::routes::all()
            .collect()
            .into_iter()
            .filter(|r| r.uri.starts_with("/api/v1/") || r.uri == "/api/openapi.json")
            .flat_map(|r| {
                let uri = r.uri.trim_end_matches('/').to_string();
                r.actions
                    .into_iter()
                    .map(move |m| (m.to_string(), uri.clone()))
            })
            .collect();
        let documented: BTreeSet<(String, String)> = ENDPOINTS
            .iter()
            .map(|e| (e.0.to_string(), e.1.to_string()))
            .collect();
        let missing: Vec<_> = routes.difference(&documented).collect();
        let extra: Vec<_> = documented.difference(&routes).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "missing {missing:?}\nextra {extra:?}"
        );
        assert_eq!(documented.len(), ENDPOINTS.len(), "repeated line");
    }

    #[test]
    fn schemas_use_the_openapi_3_0_dialect() {
        fn walk(node: &Value, at: &str) {
            match node {
                Value::Object(map) => {
                    if let Some(kind) = map.get("type") {
                        assert!(!kind.is_array() && kind != "null", "{at}: type {kind}");
                    }
                    if let Some(schema) = map.get("schema") {
                        assert!(schema.is_object(), "{at}: schema {schema}");
                    }
                    assert!(!map.contains_key(QUERY), "{at}");
                    for (key, value) in map {
                        walk(value, &format!("{at}/{key}"));
                    }
                }
                Value::Array(list) => list.iter().for_each(|v| walk(v, at)),
                _ => {}
            }
        }
        walk(&document(), "#");
    }

    /// Comentários `///` em tipos de entrada viram descrições públicas: em inglês.
    #[test]
    fn published_descriptions_are_in_english() {
        let text = document().to_string().to_lowercase();
        let found: Vec<_> = text
            .match_indices(|c| "áàâãéêíóôõúç".contains(c))
            .map(|(i, c)| &text[text[..i].rfind('"').unwrap_or(0)..i + c.len()])
            .collect();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn every_reference_in_the_document_resolves() {
        fn walk(node: &Value, doc: &Value) {
            match node {
                Value::Object(map) => {
                    if let Some(r) = map.get("$ref").and_then(Value::as_str) {
                        assert!(doc.pointer(r.trim_start_matches('#')).is_some(), "{r}");
                    }
                    map.values().for_each(|v| walk(v, doc));
                }
                Value::Array(list) => list.iter().for_each(|v| walk(v, doc)),
                _ => {}
            }
        }
        let doc = document();
        walk(&doc, &doc);
        let create = &doc["paths"]["/api/v1/admin/products"]["post"];
        assert!(create["requestBody"].is_object());
        let list = &doc["paths"]["/api/v1/admin/products"]["get"];
        assert!(list["parameters"].as_array().is_some_and(|p| !p.is_empty()));
    }
}
