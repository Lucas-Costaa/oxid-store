#!/usr/bin/env bash
# Orders bought without an account move to it only after the e-mail is proven.
# Needs a payment method and the reset link in the log (HARNESS_ENV=development); skips without.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has 'link_guest_orders' || skip_scenario "guest order linking is not in this checkout"
api_as "" GET /api/v1/storefront/payment-methods
printf '%s' "$BODY" | grep -q 'pix-mock' || skip_scenario "no payment method: start the harness with HARNESS_ENV=development"

mk_product "Guest item $SUF" 5000 20 || exit 2; VARIANT="$VARIANT_ID"

# buy EMAIL: one guest checkout. Sets ORDER_ID.
buy() {
  mk_cart "$VARIANT" 1 "" || return 1
  api_as "" POST /api/v1/storefront/checkout "$(checkout_body "$CART_ID" "$1")"
  ORDER_ID="$(jqb '.id // empty')"
}
login() {
  api_as "" POST /api/v1/storefront/auth/login "$(jq -nc --arg e "$1" --arg p "$2" '{email:$e,password:$p}')"
  TOKEN="$(jqb '.token // empty')"
}
my_orders() { api_as "$1" GET /api/v1/storefront/orders; }

GMAIL="buyer-$SUF@harness.test"; PW="Guest-pw-$SUF-9"
buy "  Buyer-$SUF@HARNESS.test "
expect_status "a guest buys without an account" 2??
FIRST="$ORDER_ID"

# Registering with someone else's e-mail proves nothing: the orders stay where they are.
VMAIL="victim-$SUF@harness.test"
buy "$VMAIL"
expect_status "another guest buys" 2??
VICTIM="$ORDER_ID"
mk_customer "$VMAIL" || exit 2
my_orders "$CUSTOMER_TOKEN"
expect_jq "registering with a password does not take the guest orders" '.items | length == 0'
api_as "$CUSTOMER_TOKEN" GET "/api/v1/storefront/orders/$VICTIM"
expect_status "nor opens one by id" 4??

api_as "" POST /api/v1/storefront/auth/password/forgot "$(jq -nc --arg e "$GMAIL" '{email:$e}')"
expect_status "a guest buyer asks for a password" 2??
LINK_TOKEN="$(grep -F "$GMAIL" "$HARNESS_DIR/core.log" | grep -oE 'reset-password\?token=[A-Za-z0-9_-]+' | tail -n 1 | cut -d= -f2)"
ok "a link is sent to the guest buyer" test -n "$LINK_TOKEN"
login "$GMAIL" "$PW"
expect_status "there is no usable password before the link" 4??
api_as "" POST /api/v1/storefront/auth/password/reset "$(jq -nc --arg t "$LINK_TOKEN" --arg p "$PW" '{token:$t,password:$p}')"
expect_status "the link sets the password" 2??
login "$GMAIL" "$PW"
expect_status "the guest signs in" 2??
my_orders "$TOKEN"
expect_jq "the order bought as a guest is in the account" '.items | length == 1'
api_as "$TOKEN" GET "/api/v1/storefront/orders/$FIRST"
expect_status "and opens by id" 2??

buy "$GMAIL"
expect_status "the same person buys again without signing in" 2??
my_orders "$TOKEN"
expect_jq "the new guest order shows up too" '.items | length == 2'

NOBODY="nobody-$SUF@harness.test"
api_as "" POST /api/v1/storefront/auth/password/forgot "$(jq -nc --arg e "$NOBODY" '{email:$e}')"
expect_status "an e-mail without purchases gets the same answer" 2??
if grep -qF "$NOBODY" <(grep 'reset-password?token=' "$HARNESS_DIR/core.log"); then
  fail "no link for an e-mail without purchases"
else
  pass "no link for an e-mail without purchases"
fi

finish
