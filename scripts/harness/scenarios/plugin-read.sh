#!/usr/bin/env bash
# Plugin read access to orders and products: grants per kind, pagination, no personal data, audit,
# and a new approval when an update asks for another kind.
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has read_orders || skip_scenario "this checkout has no plugin read access to orders"
BUILD="$SCEN_DIR/../.build"
for f in harness-reader harness-reader-carts harness-reader-denied; do
  [ -f "$BUILD/$f.oxid" ] || skip_scenario "$f.oxid not built (scripts/harness/plugins/build.sh)"
done

remove_all_plugins

api_upload /api/v1/admin/plugins/upload "$BUILD/harness-reader-denied.oxid" || true
expect_status "a module importing read_orders without asking for it is refused" "4??"

api_upload /api/v1/admin/plugins/inspect "$BUILD/harness-reader.oxid" || true
expect_jq "the review lists one grant per kind of data" '.new_permissions | contains(["capability:read:orders","capability:read:products"])'

mk_product "Read A $SUF" 1990 20 || finish
mk_product "Read B $SUF" 2990 20 || finish
mk_customer || finish
for _ in 1 2; do
  mk_cart "$VARIANT_ID" 2 "$CUSTOMER_TOKEN" || finish
  api_as "$CUSTOMER_TOKEN" POST /api/v1/storefront/checkout "$(checkout_body "$CART_ID" "$CUSTOMER_EMAIL")"
  expect_status "order placed" "2??"
done

install_plugin "$BUILD/harness-reader.oxid" harness-reader || { fail "install harness-reader"; finish; }

# read FUNCTION [INPUT_JSON]: calls the host function through the plugin webhook.
read_fn() {
  api_as "" POST /api/v1/webhooks/plugins/harness-reader \
    "$(jq -nc --arg f "$1" --argjson i "${2:-null}" '{function:$f,input:$i}')"
}

read_fn read_orders '{"limit":1}'
expect_jq "first page of orders" '.ok and (.orders|length)==1 and .has_more and (.next_cursor|length)>0'
first="$(jqb '.orders[0].order_id')"; cursor="$(jqb '.next_cursor')"
expect_jq "an order has amounts in cents and its items" '.orders[0] | .total_cents>0 and (.items|length)>0 and (.items[0].unit_price_cents|type)=="number"'
expect_jq "an order carries only the listed fields" '.orders[0] | keys - ["created_at","customer_id","discount_cents","installment_fee_cents","item_count","items","order_id","order_number","payment_method","shipping_cents","status","subtotal_cents","total_cents","updated_at"] == []'
case "$BODY" in
  *"$CUSTOMER_EMAIL"*|*"Av Paulista"*|*"Harness Customer"*) fail "personal data in read_orders" ;;
  *) pass "no e-mail, name or address in read_orders" ;;
esac

read_fn read_orders "$(jq -nc --arg c "$cursor" '{limit:100,cursor:$c}')"
expect_jq "the cursor continues after the first page" "(.orders|length)>0 and ([.orders[].order_id]|index(\"$first\"))==null and .has_more==false"
last="$(jqb '.next_cursor')"
read_fn read_orders "$(jq -nc --arg c "$last" '{cursor:$c}')"
expect_jq "nothing new keeps the same cursor" "(.orders|length)==0 and .next_cursor==\"$last\""

read_fn read_products '{"limit":100}'
expect_jq "products are listed" ".ok and ([.products[].title]|index(\"Read A $SUF\"))!=null"
expect_jq "variants have the price and never the cost" '[.products[].variants[]] | length>0 and all(has("price_cents") and (has("cost_cents")|not))'

read_fn read_orders '{"limit":101}'
expect_jq "a limit over 100 is refused" '.ok==false and (.error|contains("limit"))'
read_fn read_orders '{"cursor":"nope"}'
expect_jq "a bad cursor is refused" '.ok==false and (.error|contains("cursor"))'

api GET "/api/v1/admin/audit-logs?action=plugin_data.read&actor=harness-reader"
expect_jq "reads are in the audit log" '[.. | objects | select(.action? == "plugin_data.read")] | length>0'

api_upload /api/v1/admin/plugins/inspect "$BUILD/harness-reader-carts.oxid" || true
expect_jq "a version asking for carts needs a new approval" '.new_permissions==["capability:read:carts"] and .will_deactivate'
api_upload /api/v1/admin/plugins/upload "$BUILD/harness-reader-carts.oxid" || true
expect_status "the new version is installed" "2??"
api GET /api/v1/admin/plugins/harness-reader
expect_jq "and it stays off until the owner turns it on" '.is_active==false'

remove_all_plugins
finish
