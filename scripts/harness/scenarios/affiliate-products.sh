#!/usr/bin/env bash
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

affiliate_url='https://marketplace.example/item/42?ref=shop%2F42&campaign=summer'
listing="$(jq -nc --arg title "Affiliate $SUF" --arg url "$affiliate_url" \
  '{title:$title, description:"A marketplace listing", status:"active", product_type:"affiliate", affiliate_url:$url}')"

api POST /api/v1/admin/products "$(jq 'del(.affiliate_url)' <<< "$listing")"
expect_status "an affiliate listing requires a destination" 400
api POST /api/v1/admin/products "$(jq '.affiliate_url = "javascript:alert(1)"' <<< "$listing")"
expect_status "a non-web destination is refused" 400
api POST /api/v1/admin/products "$listing"
expect_status "create an affiliate listing without SKUs" 2??
affiliate_id="$(jqb '.id // empty')"
affiliate_slug="$(jqb '.slug // empty')"

api POST "/api/v1/admin/products/$affiliate_id/variants" '{"sku":"AFFILIATE","title":"Default","price_cents":1000}'
expect_status "an affiliate listing cannot receive a new SKU" 400
api_as "" GET "/api/v1/storefront/products/$affiliate_slug"
expect_status "the listing is public" 200
expect_jq "the public listing keeps the full link and description" \
  ".product_type == \"affiliate\" and .affiliate_url == \"$affiliate_url\" and .description == \"A marketplace listing\" and .variants == []"
api_as "" GET "/p/$affiliate_slug"
structured_product="$(printf '%s' "$BODY" | python3 -c '
import json, re, sys
for block in re.findall(r"<script type=\"application/ld\+json\">(.*?)</script>", sys.stdin.read()):
    data = json.loads(block)
    if data.get("@type") == "Product":
        print(block)
')"
if jq -e --arg url "$affiliate_url" '.offers == [{"@type":"Offer","url":$url}]' \
    <<< "$structured_product" >/dev/null; then
  pass "SEO keeps the external offer with no invented price or stock"
else
  fail "the affiliate offer is missing or contains invented price or stock"
fi

mk_product "Convert to affiliate $SUF" 1000 4 || { fail "could not create a physical product"; finish; }
api PUT "/api/v1/admin/products/$PRODUCT_ID/variants/$VARIANT_ID" '{"cost_cents":250}'
expect_status "set the physical SKU's stock cost" 200
affiliate_sku="$(jqb '.sku')"
api GET /api/v1/admin/dashboard
stock_count="$(jqb '.low_stock_variants')"
api GET /api/v1/admin/dashboard/health
stock_cost="$(jqb '.stock_cost_cents')"
mk_cart "$VARIANT_ID" 1 || { fail "could not create a cart"; finish; }
expect_status "a physical product can be added" 2??
item_id="$(jqb '.items[0].id // empty')"
conversion="$(jq -nc --arg url "$affiliate_url" '{product_type:"affiliate", affiliate_url:$url}')"
api PUT "/api/v1/admin/products/$PRODUCT_ID" "$conversion"
expect_status "convert a product with a SKU" 200
api GET /api/v1/admin/dashboard
expect_jq "converted SKU is excluded from the low-stock count" ".low_stock_variants == ($stock_count - 1)"
api GET /api/v1/admin/dashboard/health
expect_jq "converted SKU is excluded from inventory value and alerts" \
  ".stock_cost_cents == ($stock_cost - 1000) and ([.restock[], .idle[]] | all(.sku != \"$affiliate_sku\"))"
api PUT "/api/v1/admin/products/$PRODUCT_ID/variants/$VARIANT_ID" '{"stock_quantity":8}'
expect_status "converted SKU cannot receive a local stock adjustment" 400
api_as "" GET "/api/v1/storefront/products/$PRODUCT_SLUG"
expect_jq "converted products no longer advertise their former SKUs" '.product_type == "affiliate" and .variants == []'

api_as "" POST "/api/v1/storefront/carts/$CART_ID/items" "$(jq -nc --arg variant "$VARIANT_ID" '{variant_id:$variant, quantity:1}')"
expect_status "block cart additions for the former SKU" 400
api_as "" PATCH "/api/v1/storefront/carts/$CART_ID/items/$item_id" '{"quantity":2}'
expect_status "block quantity changes on an affiliate cart line" 400
api_as "" GET "/api/v1/storefront/carts/$CART_ID"
expect_jq "the stale cart line has no available stock or shippable weight" \
  '.items[0] | .available_stock == 0 and .requires_shipping == false and .weight_grams == 0'
expect_jq "affiliate-only cart keeps the line removable and excludes it from totals" \
  '.items[0].is_affiliate and .items[0].line_total_cents == 0 and .items_count == 0 and .total_cents == 0'

affiliate_product_id="$PRODUCT_ID"
affiliate_variant_id="$VARIANT_ID"
affiliate_cart_id="$CART_ID"
affiliate_slug="$PRODUCT_SLUG"
mk_product "Affiliate mixed cart physical $SUF" 2100 10 || { fail "could not create a physical control"; finish; }
physical_variant_id="$VARIANT_ID"
api GET "/api/v1/admin/products/$PRODUCT_ID"
physical_sku="$(jqb '.variants[0].sku')"
api_as "" POST "/api/v1/storefront/carts/$affiliate_cart_id/items" \
  "$(jq -nc --arg variant "$physical_variant_id" '{variant_id:$variant, quantity:2}')"
expect_status "a mixed cart can still have physical stock" 200
expect_jq "only physical units and prices contribute to the mixed cart" \
  '.items_count == 2 and .subtotal_cents == 4200 and .total_cents == 4200'

shipping_dir="$HARNESS_ROOT/scripts/harness/.build"
affiliate_quote="$(jq -nc --arg sku "${affiliate_sku,,}" \
  '{dest_zip:"20040020",items:[{sku:(" " + $sku + " "),quantity:1,weight_grams:8000}]}')"
mixed_quote="$(jq -c --arg sku "$physical_sku" \
  '.items += [{sku:$sku,quantity:2,weight_grams:300}]' <<< "$affiliate_quote")"

check_plugin_state() {
  local state="$1" payment="$2" expected_quote="$3"
  api_as "" POST /api/v1/storefront/shipping/rates "$affiliate_quote"
  expect_status "$state: affiliate-only quote answers" 200
  expect_jq "$state: affiliate-only quote has no rates" '. == []'
  api_as "" POST /api/v1/storefront/shipping/rates "$mixed_quote"
  expect_status "$state: mixed quote answers" 200
  expect_jq "$state: mixed quote uses only the physical SKU's weight when shipping is enabled" "$expected_quote"
  api_as "" POST /api/v1/storefront/checkout "$(checkout_body "$affiliate_cart_id" "affiliate-$SUF@harness.test" \
    "$(jq -nc --arg provider "$payment" '{payment_plugin_id:$provider,payment_method:"pix"}')")"
  expect_status "$state: checkout refuses a cart that predates the conversion" 400
  expect_jq "$state: checkout identifies the affiliate before calling a plugin" '.description | contains("produtos afiliados")'
  api GET "/api/v1/admin/products/$affiliate_product_id"
  expect_jq "$state: affiliate's old stock remains untouched and unreserved" \
    '.variants[0] | .stock_quantity == 4 and .reserved_quantity == 0'
}

remove_all_plugins
api PUT /api/v1/admin/settings '{"shipping_origin_zip":"01001000","default_locale":"pt-BR"}'
check_plugin_state "no plugin" pix-mock '. == []'
for locale in en-US es-ES; do
  api PUT /api/v1/admin/settings "$(jq -nc --arg locale "$locale" '{default_locale:$locale}')"
  api_as "" POST /api/v1/storefront/checkout "$(checkout_body "$affiliate_cart_id" "locale-$SUF@harness.test")"
  expect_status "$locale: the stale cart is rejected" 400
  if [ "$locale" = en-US ]; then
    expect_jq "$locale: checkout explains what to remove" '.description | contains("affiliate products")'
  else
    expect_jq "$locale: checkout explains what to remove" '.description | contains("productos afiliados")'
  fi
done
api PUT /api/v1/admin/settings '{"default_locale":"pt-BR"}'
if [ -f "$shipping_dir/harness-shipping.oxid" ] &&
   [ -f "$shipping_dir/harness-payment.oxid" ] &&
   [ -f "$shipping_dir/harness-payment-installments.oxid" ]; then
  api_upload /api/v1/admin/plugins/upload "$shipping_dir/harness-shipping.oxid"
  expect_status "install the disabled shipping plugin" 2??
  api GET /api/v1/admin/plugins
  expect_jq "the shipping plugin is disabled" 'any(.[]; .slug == "harness-shipping" and .is_active == false)'
  check_plugin_state "plugin disabled" pix-mock '. == []'

  api PUT /api/v1/admin/plugins/harness-shipping/config '{"mode":"weight"}'
  expect_status "configure the shipping test plugin by weight" 200
  api PATCH /api/v1/admin/plugins/harness-shipping/toggle '{"is_active":true}'
  expect_status "enable the shipping plugin" 200
  weight_quote='length == 1 and .[0].rates[0].price_cents == 600'
  install_plugin "$shipping_dir/harness-payment.oxid" harness-payment '{}' || exit 2
  api GET /api/v1/admin/plugins
  expect_jq "the active payment plugin has no capability flag" \
    'any(.[]; .slug == "harness-payment" and .is_active and (.manifest.supports_installments | not))'
  check_plugin_state "active plugin without capability flag" harness-payment "$weight_quote"

  api PATCH /api/v1/admin/plugins/harness-payment/toggle '{"is_active":false}'
  expect_status "disable the payment plugin without the capability flag" 200
  install_plugin "$shipping_dir/harness-payment-installments.oxid" harness-payment-installments '{}' || exit 2
  api GET /api/v1/admin/plugins
  expect_jq "the active payment plugin declares its capability flag" \
    'any(.[]; .slug == "harness-payment-installments" and .is_active and .manifest.supports_installments)'
  check_plugin_state "active plugin with capability flag" harness-payment-installments "$weight_quote"

  mk_cart "$physical_variant_id" 1 || exit 2
  api_as "" POST /api/v1/storefront/checkout "$(checkout_body "$CART_ID" "reserved-$SUF@harness.test" \
    '{"payment_plugin_id":"harness-payment-installments","payment_method":"pix","shipping_service_code":"HARNESS-WEIGHT","shipping_plugin_slug":"harness-shipping"}')"
  expect_status "place a physical order that reserves stock" 200
  reserved_order="$(jqb '.id')"
  api PUT "/api/v1/admin/products/$PRODUCT_ID" "$conversion"
  expect_status "reject conversion while stock is reserved" 400
  expect_jq "explain that stock is still reserved" '.description | contains("stock reservations")'
  api PATCH "/api/v1/admin/orders/$reserved_order/status" '{"status":"canceled"}'
  expect_status "cancel the pending order" 200
  api PUT "/api/v1/admin/products/$PRODUCT_ID" "$conversion"
  expect_status "allow conversion after releasing the reservation" 200
else
  skip "remaining plugin states require the shipping and payment fixtures (run scripts/harness/plugins/build.sh)"
fi
remove_all_plugins

mk_product "Affiliate subscription $SUF" 2500 0 '{"product_type":"digital"}' || exit 2
api POST /api/v1/admin/subscription-plans "$(jq -nc --arg variant "$VARIANT_ID" \
  '{name:"Affiliate subscription test",variant_id:$variant,price_cents:2500,billing_interval:"month"}')"
expect_status "create a digital subscription plan" 200
plan_id="$(jqb '.id')"
mk_customer "affiliate-subscriber-$SUF@harness.test" || exit 2
api_as "$CUSTOMER_TOKEN" POST /api/v1/storefront/subscriptions "$(jq -nc --arg plan "$plan_id" '{plan_id:$plan}')"
expect_status "start a subscription" 200
subscription_id="$(jqb '.subscription_id')"
subscription_order="$(jqb '.order_id')"
api PATCH "/api/v1/admin/orders/$subscription_order/status" '{"status":"paid"}'
expect_status "activate the subscription with its first payment" 200
for _ in $(seq 1 30); do
  api_as "$CUSTOMER_TOKEN" GET /api/v1/storefront/subscriptions
  if [ "$(jqb 'any(.[]; .status == "active")')" = true ]; then break; fi
  sleep 1
done
expect_jq "the subscription is active" 'any(.[]; .status == "active")'
api PUT "/api/v1/admin/products/$PRODUCT_ID" "$conversion"
expect_status "reject conversion while the subscription is active" 400
expect_jq "explain that the subscription must end" '.description | contains("open subscriptions")'
api_as "$CUSTOMER_TOKEN" POST "/api/v1/storefront/subscriptions/$subscription_id" '{"action":"cancel_now"}'
expect_status "cancel the subscription" 200
api PUT "/api/v1/admin/products/$PRODUCT_ID" "$conversion"
expect_status "allow conversion after the subscription ends" 200
api_as "$CUSTOMER_TOKEN" POST /api/v1/storefront/subscriptions "$(jq -nc --arg plan "$plan_id" '{plan_id:$plan}')"
expect_status "reject subscribing through an old plan after conversion" 400

api_as "" DELETE "/api/v1/storefront/carts/$affiliate_cart_id/items/$item_id"
expect_status "the customer can remove the line" 200

api PUT "/api/v1/admin/products/$affiliate_product_id" '{"product_type":"physical"}'
expect_status "switch back to physical" 200
api_as "" GET "/api/v1/storefront/products/$affiliate_slug"
expect_jq "the original stock remains available and the link is cleared" \
  ".product_type == \"physical\" and .affiliate_url == null and .variants[0].id == \"$affiliate_variant_id\" and .variants[0].available_stock == 4"
finish
