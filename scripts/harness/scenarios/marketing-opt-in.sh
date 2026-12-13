#!/usr/bin/env bash
# Marketing opt-in: off by default, stored with date and origin, withdrawable, and what read_carts
# follows. Needs a payment method and the reset link in the log (HARNESS_ENV=development).
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has 'marketing_opt_ins' || skip_scenario "the marketing opt-in is not in this checkout"
api_as "" GET /api/v1/storefront/payment-methods
printf '%s' "$BODY" | grep -q 'pix-mock' || skip_scenario "no payment method: start the harness with HARNESS_ENV=development"

ACCOUNT=/api/v1/storefront/account/marketing
mk_product "Opt-in item $SUF" 5000 50 || exit 2; VARIANT="$VARIANT_ID"

# register_opted EMAIL: a customer who ticks the box at signup. Sets TOKEN, ID, PASSWORD.
register_opted() {
  PASSWORD="Pw-$(rand 12)"
  local try
  for try in 1 2 3 4 5; do
    api_as "" POST /api/v1/storefront/auth/register \
      "$(jq -nc --arg e "$1" --arg p "$PASSWORD" '{name:"Harness Customer",email:$e,password:$p,marketing_opt_in:true}')"
    [ "$STATUS" = 429 ] || break
    sleep 15
  done
  TOKEN="$(jqb '.token // empty')"; ID="$(jqb '.user.id // empty')"
}
# buy TOKEN EMAIL EXTRA_JSON: one checkout.
buy() {
  mk_cart "$VARIANT" 1 "$1" || return 1
  api_as "$1" POST /api/v1/storefront/checkout "$(checkout_body "$CART_ID" "$2" "$3")"
}

# Off by default, and a cookie choice is not an opt-in.
AMAIL="a-$SUF@harness.test"
mk_customer "$AMAIL" || exit 2; A="$CUSTOMER_TOKEN"; A_ID="$CUSTOMER_ID"
api_as "$A" POST /api/v1/storefront/privacy/consent \
  "$(jq -nc --arg v "$(cat /proc/sys/kernel/random/uuid)" '{visitor_id:$v,analytics:true,marketing:true}')"
expect_status "A accepts marketing cookies" 2??
api_as "$A" GET "$ACCOUNT"
expect_jq "off by default, without date or origin" '.opted_in == false and .changed_at == null and .origin == null'
api_as "" GET "$ACCOUNT"
expect_status "the choice needs a signed-in customer" 401

BMAIL="b-$SUF@harness.test"
register_opted "$BMAIL"; B="$TOKEN"; B_ID="$ID"; B_PW="$PASSWORD"
api_as "$B" GET "$ACCOUNT"
expect_jq "ticked at signup: date and origin are stored" '.opted_in and .origin == "signup" and .changed_at != null'

# read_carts follows the opt-in, not the cookie choice.
mk_cart "$VARIANT" 1 "$A"
mk_cart "$VARIANT" 1 "$B"
READER="$HARNESS_ROOT/scripts/harness/.build/harness-cart-reader.oxid"
if [ -f "$READER" ]; then
  remove_all_plugins
  install_plugin "$READER" harness-cart-reader || exit 2
  echo "waiting for the carts to be idle for a minute ..."
  sleep 62
  panel() { api GET "/api/v1/admin/customers/$1/panels"; }
  listed() { printf '%s' "$BODY" | jq -e --arg e "$1" '[.. | .rows? // empty | .[][]] | index($e) != null' >/dev/null; }
  panel "$A_ID"
  ok "read_carts lists the customer who opted in" listed "$BMAIL"
  if listed "$AMAIL"; then fail "read_carts ignores the cookie choice"; else pass "read_carts ignores the cookie choice"; fi
  ok "read_customer_cart says A did not opt in" grep -q 'marketing_consent=false' <<<"$BODY"
  api_as "$B" PUT "$ACCOUNT" '{"opted_in":false}'
  panel "$B_ID"
  if listed "$BMAIL"; then fail "a withdrawal takes the cart out"; else pass "a withdrawal takes the cart out"; fi
  ok "read_customer_cart follows the withdrawal" grep -q 'marketing_consent=false' <<<"$BODY"
  remove_all_plugins
else
  skip "read_carts: build the plugins (plugins/build.sh)"
  api_as "$B" PUT "$ACCOUNT" '{"opted_in":false}'
fi

api_as "$B" GET "$ACCOUNT"
expect_jq "withdrawn on the account page" '.opted_in == false and .origin == "account"'
api_as "$B" PUT "$ACCOUNT" '{"opted_in":true}'
expect_jq "turned on again on the account page" '.opted_in and .origin == "account"'

# Checkout: ticking turns it on, leaving it unticked never withdraws.
buy "$A" "$AMAIL" '{}'
expect_status "A buys without ticking" 2??
api_as "$A" GET "$ACCOUNT"
expect_jq "still off" '.opted_in == false'
buy "$A" "$AMAIL" '{"marketing_opt_in":true}'
expect_status "A buys and ticks the box" 2??
api_as "$A" GET "$ACCOUNT"
expect_jq "on, from the checkout" '.opted_in and .origin == "checkout"'
buy "$A" "$AMAIL" '{}'
api_as "$A" GET "$ACCOUNT"
expect_jq "a checkout without the box does not withdraw" '.opted_in'
api GET "/api/v1/admin/customers/$A_ID"
expect_jq "the Admin sees the choice with date and origin" '.marketing_opt_in | .opted_in and .origin == "checkout" and .changed_at != null'

# A guest's box stays with the order until the e-mail is proven.
GMAIL="guest-$SUF@harness.test"; GPW="Guest-pw-$SUF-9"
buy "" "$GMAIL" '{"marketing_opt_in":true}'
expect_status "a guest buys and ticks the box" 2??
# Someone else typing the address of an existing account changes nothing in it.
api_as "$B" PUT "$ACCOUNT" '{"opted_in":false}'
buy "" "$BMAIL" '{"marketing_opt_in":true}'
api_as "$B" GET "$ACCOUNT"
expect_jq "a guest checkout with B's e-mail does not opt B in" '.opted_in == false'

api_as "" POST /api/v1/storefront/auth/password/forgot "$(jq -nc --arg e "$GMAIL" '{email:$e}')"
LINK="$(grep -F "$GMAIL" "$HARNESS_DIR/core.log" | grep -oE 'reset-password\?token=[A-Za-z0-9_-]+' | tail -n 1 | cut -d= -f2)"
api_as "" POST /api/v1/storefront/auth/password/reset "$(jq -nc --arg t "$LINK" --arg p "$GPW" '{token:$t,password:$p}')"
expect_status "the guest sets a password through the link" 2??
api_as "" POST /api/v1/storefront/auth/login "$(jq -nc --arg e "$GMAIL" --arg p "$GPW" '{email:$e,password:$p}')"
G="$(jqb '.token // empty')"
api_as "$G" GET "$ACCOUNT"
expect_jq "the guest's choice is now in the account" '.opted_in and .origin == "checkout"'

# LGPD: export and deletion.
api_as "$B" GET /api/v1/storefront/account/export
expect_jq "the export carries the current choice and every change" \
  '.marketing_opt_in | .current.opted_in == false and (.history | map(.origin) == ["signup","account","account","account"]) and all(.history[]; .changed_at != null)'
api_as "$B" PUT "$ACCOUNT" '{"opted_in":true}'
api_as "$B" POST /api/v1/storefront/account/delete "$(jq -nc --arg p "$B_PW" '{password:$p}')"
expect_status "B deletes the account" 2??
api GET "/api/v1/admin/customers/$B_ID"
expect_jq "the choice goes with the account" '.marketing_opt_in | .opted_in == false and .changed_at == null'

finish
