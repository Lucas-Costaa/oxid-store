#!/usr/bin/env bash
# Invoices issued by an ERP: the CPF/CNPJ setting at checkout, the data a plugin gets only with its
# own approval, the record_invoice action, what the Admin and the customer see, the e-mail, the data
# export and account deletion. Needs HARNESS_ENV=development (pix-mock).
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has record_invoice || skip_scenario "this checkout has no invoice support"
[ "${ENV_NAME:-}" = development ] || skip_scenario "needs HARNESS_ENV=development (pix-mock)"
BUILD="$SCEN_DIR/../.build"

CPF="529.982.247-25"
KEY="35260111222333000181550010000000421000000427"
DANFE="https://erp.harness.invalid/danfe/42.pdf"

# sql QUERY: one value from the harness database (never the dev one).
sql() {
  printf '%s' "$1" | docker exec -i "$PG_CONTAINER" sh -c 'psql -U "$POSTGRES_USER" -d "$0" -tA' "$DB_NAME"
}
# wait_for COMMAND...: tries for up to 90 seconds (events and plugin jobs run in the background).
wait_for() { local i; for i in $(seq 1 90); do "$@" && return 0; sleep 1; done; return 1; }
settings() { api PUT /api/v1/admin/settings "$1"; }
place() { # place EXTRA_JSON: a signed-in order. Sets ORDER_ID.
  mk_cart "$VARIANT_ID" 2 "$CUSTOMER_TOKEN" || return 1
  api_as "$CUSTOMER_TOKEN" POST /api/v1/storefront/checkout \
    "$(checkout_body "$CART_ID" "$CUSTOMER_EMAIL" "$(jq -nc --argjson x "$1" '{payment_plugin_id:"pix-mock"} + $x')")"
  ORDER_ID="$(jqb '.id // empty')"
}
pay() { api PATCH "/api/v1/admin/orders/$1/status" '{"status":"paid"}'; }
record() { api PUT "/api/v1/admin/orders/$1/invoice" "$2"; }
erp() { api_as "" POST /api/v1/webhooks/plugins/harness-erp "$1"; }
invoice_json() { jq -nc --arg k "$KEY" --arg d "$DANFE" --argjson x "${1:-{\}}" \
  '{status:"authorized",number:"42",series:"1",access_key:$k,danfe_url:$d,xml_url:"https://erp.harness.invalid/xml/42.xml"} + $x'; }
invoice_mails() { sql "SELECT COUNT(*) FROM email_outbox WHERE subject LIKE '%$1%' AND (subject LIKE 'Invoice%' OR subject LIKE 'Nota fiscal%')"; }
seen_has_data() { erp "$(jq -nc --arg o "$1" '{seen:$o}')"; [ "$(jqb '.seen.invoice_data != null or .seen.order != null')" = true ]; }

remove_all_plugins
settings '{"require_customer_document":false}'
# A mail server that answers nothing: messages stay in the outbox, where they are checked.
api PUT /api/v1/admin/email/settings '{"enabled":true,"smtp_host":"127.0.0.1","smtp_port":1,"smtp_security":"none","from_email":"store@harness.test","order_emails":true}'
expect_status "e-mail configured" "2??"

mk_product "Invoice $SUF" 4990 30 '{"ncm":"61091000"}' || finish
api PUT "/api/v1/admin/products/$PRODUCT_ID/variants/$VARIANT_ID" '{"gtin":"7891234567895"}'
mk_customer || finish

# --- The setting, without any plugin ------------------------------------------------------------
api_as "" GET /api/v1/storefront/settings
expect_jq "the setting is off by default" '.require_customer_document==false'
place '{}'
expect_status "off: checkout needs no document" "2??"
PLAIN_ORDER="$ORDER_ID"

record "$PLAIN_ORDER" "$(invoice_json)"
expect_status "an order awaiting payment takes no invoice" 400
pay "$PLAIN_ORDER"; expect_status "order paid" "2??"
record "$PLAIN_ORDER" "$(invoice_json)"
expect_status "no plugin: the owner can record the invoice by hand" 200

settings '{"require_customer_document":true}'
expect_jq "the setting is saved" '.require_customer_document==true'
api_as "" GET /api/v1/storefront/payment-methods
expect_jq "every way to pay asks for the document" 'length>0 and all(.requires_document)'
place '{}'
expect_status "on: checkout without a document is refused" 400
place '{"customer_document":"529.982.247-24"}'
expect_status "a document with wrong digits is refused" 400
place "$(jq -nc --arg d "$CPF" '{customer_document:$d}')"
expect_status "a valid CPF is accepted" "2??"
ORDER="$ORDER_ID"; NUMBER="$(jqb '.order_number')"
expect_jq "the order response carries no document" '(tostring|contains("52998224725"))|not'

# A gateway that does not ask for the document never receives it, even when the store collects it.
if [ -f "$BUILD/harness-payment.oxid" ]; then
  install_plugin "$BUILD/harness-payment.oxid" harness-payment || { fail "install harness-payment"; finish; }
  place "$(jq -nc --arg d "$CPF" '{customer_document:$d,payment_plugin_id:"harness-payment",payment_method:"pix"}')"
  expect_jq "the gateway gets no CPF it did not ask for" '.payment_payload.document_received==false'
  remove_all_plugins
fi

[ -f "$BUILD/harness-erp.oxid" ] && [ -f "$BUILD/harness-erp-nodata.oxid" ] || {
  skip "harness-erp not built (scripts/harness/plugins/build.sh): plugin checks"
  settings '{"require_customer_document":false}'
  finish
}

# --- Approval: order_details alone never carries the document -------------------------------------
install_plugin "$BUILD/harness-erp-nodata.oxid" harness-erp || { fail "install harness-erp"; finish; }
pay "$ORDER"; expect_status "order paid" "2??"
ok "the plugin gets the event" wait_for seen_has_data "$ORDER"
expect_jq "with order_details only: no invoice data" '.seen.invoice_data==null and .seen.order.customer_email!=null'
case "$BODY" in *52998224725*) fail "the CPF reached a plugin without invoice_data" ;; *) pass "no CPF without invoice_data" ;; esac
api_as "" GET "/api/v1/webhooks/plugins/harness-erp?code=abc&state=x"
expect_status "without oauth_callback the webhook does not answer GET" 404

api_upload /api/v1/admin/plugins/inspect "$BUILD/harness-erp.oxid" || true
expect_jq "the update asks for the invoice data as a grant of its own" \
  '(.new_permissions|sort)==["data:invoice","inbound:oauth_callback"] and .will_deactivate'
api_upload /api/v1/admin/plugins/upload "$BUILD/harness-erp.oxid" || true
expect_status "new version installed" "2??"
api GET /api/v1/admin/plugins/harness-erp
expect_jq "and off until the owner approves" '.is_active==false'
erp "$(jq -nc --arg o "$ORDER" '{seen:$o}')"
expect_status "plugin off: its webhook answers nothing" "4??"

place "$(jq -nc --arg d "$CPF" '{customer_document:$d}')"; OFF_ORDER="$ORDER_ID"
pay "$OFF_ORDER"
sleep 8
ok "plugin off: nothing is queued for it" test "$(sql "SELECT COUNT(*) FROM plugin_jobs WHERE plugin_slug='harness-erp' AND payload::text LIKE '%$OFF_ORDER%'")" = 0

# --- Approved: the data, the action, what people see ----------------------------------------------
api PUT /api/v1/admin/plugins/harness-erp/config "$(jq -nc --arg s "state-$SUF" '{auto_authorize:"no",oauth_state:$s}')"
api PATCH /api/v1/admin/plugins/harness-erp/toggle '{"is_active":true}'
expect_status "the owner approves" "2??"
place "$(jq -nc --arg d "$CPF" '{customer_document:$d}')"; ERP_ORDER="$ORDER_ID"; ERP_NUMBER="$(jqb '.order_number')"
pay "$ERP_ORDER"
ok "the plugin gets the paid order" wait_for seen_has_data "$ERP_ORDER"
expect_jq "customer, document and address" '.seen.invoice_data | .customer.document=="52998224725" and .customer.name!=null and .customer.email!=null and .shipping_address.zip=="01310100" and .shipping_address.city!=null'
expect_jq "amounts in cents and the payment method" '.seen.invoice_data | .total_cents==.subtotal_cents+.shipping_cents-.discount_cents+.installment_fee_cents and (.installment_fee_cents|type)=="number" and has("payment_method")'
expect_jq "items with SKU, title, quantity, price, NCM and GTIN" '.seen.invoice_data.items[0] | .sku!=null and .title!=null and .quantity==2 and .unit_price_cents==4990 and .ncm=="61091000" and .gtin=="7891234567895"'
external_id_set() { api GET "/api/v1/admin/orders/$ERP_ORDER"; [ "$(jqb '.external_id')" = "erp-$ERP_ORDER" ]; }
ok "the ERP order id is stored on the order" wait_for external_id_set
note_shown() { api GET /api/v1/admin/plugin-jobs/harness-erp; [ "$(jqb '[.[]|select(.last_error=="kept by the harness ERP")]|length > 0')" = true ]; }
ok "the plugin's note shows with the event" wait_for note_shown

act() { erp "$(jq -nc --arg o "$ERP_ORDER" --argjson i "$1" '{actions:[$i + {type:"record_invoice",order_id:$o}]}')"; }
act "$(invoice_json "{\"danfe_url\":\"http://erp.harness.invalid/a.pdf\"}")"
expect_jq "an http link is refused" '.refused_actions==1'
act "$(invoice_json '{"access_key":"123"}')"
expect_jq "a short access key is refused" '.refused_actions==1'
act '{"status":"pending"}'
expect_jq "a pending invoice is recorded" '.refused_actions==0'
api_as "$CUSTOMER_TOKEN" GET "/api/v1/storefront/orders/$ERP_ORDER"
expect_jq "the customer does not see a pending one" '.invoice==null'

act "$(invoice_json)"
expect_jq "the authorized invoice is recorded" '.refused_actions==0'
api GET "/api/v1/admin/orders/$ERP_ORDER"
expect_jq "the Admin sees it" ".invoice.status==\"authorized\" and .invoice.number==\"42\" and .invoice.access_key==\"$KEY\" and .invoice.danfe_url==\"$DANFE\""
stamp="$(jqb '.invoice.updated_at')"
api_as "$CUSTOMER_TOKEN" GET "/api/v1/storefront/orders/$ERP_ORDER"
expect_jq "the customer sees it" ".invoice.status==\"authorized\" and .invoice.danfe_url==\"$DANFE\""
mailed() { [ "$(invoice_mails "$ERP_NUMBER")" = 1 ]; }
ok "the customer is e-mailed" wait_for mailed
ok "the e-mail has the key and the link" test "$(sql "SELECT COUNT(*) FROM email_outbox WHERE subject LIKE '%$ERP_NUMBER%' AND body LIKE '%$KEY%' AND body LIKE '%$DANFE%'")" = 1

audits() { sql "SELECT COUNT(*) FROM audit_logs WHERE action='invoice.record' AND entity_id='$ERP_ORDER'"; }
before="$(audits)"
act "$(invoice_json)"
expect_jq "the same invoice again is accepted" '.refused_actions==0'
api GET "/api/v1/admin/orders/$ERP_ORDER"
expect_jq "and changes nothing" ".invoice.updated_at==\"$stamp\""
ok "no new audit entry" test "$(audits)" = "$before"
ok "audit entries with the plugin as the author" test "$(sql "SELECT COUNT(*) FROM audit_logs WHERE action='invoice.record' AND entity_id='$ERP_ORDER' AND actor_label LIKE '%harness-erp%'")" -ge 1
act '{"status":"pending"}'
expect_jq "a late pending notice is refused" '.refused_actions==1'
sleep 6
ok "still one invoice e-mail" test "$(invoice_mails "$ERP_NUMBER")" = 1

api_as "$ADMIN_TOKEN" POST /api/v1/mcp "$(jq -nc '{jsonrpc:"2.0",id:1,method:"tools/list"}')"
if [ "$STATUS" = 200 ]; then expect_jq "the MCP lists record_order_invoice" '[..|.name?]|index("record_order_invoice")!=null'; fi

# --- OAuth return -------------------------------------------------------------------------------
api_as "" GET "/api/v1/webhooks/plugins/harness-erp?code=abc&state=wrong"
expect_status "a wrong state is refused" 403
api_as "" GET "/api/v1/webhooks/plugins/harness-erp?code=secret-code-$SUF&state=state-$SUF&order_id=$ERP_ORDER"
expect_jq "the authorization return reaches the plugin" '.connected==true'
ok "the token is encrypted in the database" test "$(sql "SELECT COUNT(*) FROM plugin_data WHERE key='secret:oauth' AND value::text NOT LIKE '%secret-code%'")" = 1
api GET "/api/v1/admin/orders/$ERP_ORDER"
expect_jq "actions returned to a GET do not run" ".external_id==\"erp-$ERP_ORDER\""

# --- Privacy --------------------------------------------------------------------------------------
api_as "$CUSTOMER_TOKEN" GET /api/v1/storefront/account/export
expect_jq "the data export has the invoice" "[.orders[]|select(.order_number==\"$ERP_NUMBER\")|.invoice.access_key]==[\"$KEY\"]"
for id in $(sql "SELECT id FROM orders WHERE customer_id='$CUSTOMER_ID' AND status<>'canceled'"); do
  api PATCH "/api/v1/admin/orders/$id/status" '{"status":"delivered"}'
done
api_as "$CUSTOMER_TOKEN" POST /api/v1/storefront/account/delete "$(jq -nc --arg p "$CUSTOMER_PASSWORD" '{password:$p}')"
expect_status "account deleted" "2??"
api GET "/api/v1/admin/orders/$ERP_ORDER"
expect_jq "the links go with the account, number and key stay" ".invoice.danfe_url==null and .invoice.xml_url==null and .invoice.number==\"42\" and .invoice.access_key==\"$KEY\""
act "$(invoice_json)"
api GET "/api/v1/admin/orders/$ERP_ORDER"
expect_jq "and do not come back" '.invoice.danfe_url==null'

remove_all_plugins
settings '{"require_customer_document":false}'
api PUT /api/v1/admin/email/settings '{"enabled":false,"smtp_port":587,"smtp_security":"starttls"}'
finish
