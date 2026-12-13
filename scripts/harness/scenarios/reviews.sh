#!/usr/bin/env bash
# Product reviews: off by default, only signed-in buyers, one per product, owner approval before
# anything is public, photo checks, limits, ownership, and erasure with the customer.
# Needs a payment method to place orders (HARNESS_ENV=development gives pix-mock); skips without one.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has 'reviews_enabled' || skip_scenario "product reviews are not in this checkout"
api_as "" GET /api/v1/storefront/payment-methods
printf '%s' "$BODY" | grep -q 'pix-mock' || skip_scenario "no payment method: start the harness with HARNESS_ENV=development"

TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
SF=/api/v1/storefront
set_status() { api PATCH "/api/v1/admin/orders/$1/status" "$(jq -nc --arg s "$2" '{status:$s}')"; }
set_reviews() { api PUT /api/v1/admin/settings "$(jq -nc --argjson v "$1" '{reviews_enabled:$v}')"; }

# buy EMAIL TOKEN [STATUS]: one order with $VARIANT_ID, then set to STATUS (default delivered). Sets ORDER_ID.
buy() {
  mk_cart "$VARIANT_ID" 1 "$2" || return 1
  api_as "$2" POST $SF/checkout "$(checkout_body "$CART_ID" "$1" '{"payment_plugin_id":"pix-mock"}')"
  ORDER_ID="$(jqb '.id // empty')"
  [ -n "$ORDER_ID" ] || { echo "buy: HTTP $STATUS $BODY" >&2; return 1; }
  [ "${3:-delivered}" = pending_payment ] || set_status "$ORDER_ID" "${3:-delivered}"
}
review_body() { jq -nc --argjson r "$1" --arg b "$2" '{rating:$r,title:"Good",body:$b}'; }
# upload TOKEN REVIEW_ID FILE: multipart upload as a customer.
upload() {
  local saved="$API_TOKEN"; API_TOKEN="$1"
  api_upload "$SF/reviews/$2/images" "$3"
  API_TOKEN="$saved"
}

# A tiny PNG that carries a text chunk with a "location", and a JPEG with an EXIF-like segment.
python3 - "$TMP" <<'PY'
import struct, sys, zlib
d = sys.argv[1]
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)) \
    + chunk(b"tEXt", b"Comment\x00SECRETGPS-12.34") \
    + chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00")) + chunk(b"IEND", b"")
open(d + "/photo.png", "wb").write(png)
jpg = b"\xff\xd8" + b"\xff\xe1\x00\x0cExif\x00SECRETGPS" + b"\xff\xda\x00\x02\x11\x22\xff\xd9"
open(d + "/photo.jpg", "wb").write(jpg)
open(d + "/fake.jpg", "wb").write(b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>")
open(d + "/big.png", "wb").write(b"\x89PNG\r\n\x1a\n" + b"\0" * (6 * 1024 * 1024))
PY

mk_product "Reviewed $SUF" 5000 50 || exit 2; SLUG="$PRODUCT_SLUG"; PID="$PRODUCT_ID"
mk_customer "buyer-$SUF@harness.test" || exit 2; BUYER="$CUSTOMER_TOKEN"
mk_customer "other-$SUF@harness.test" || exit 2; OTHER="$CUSTOMER_TOKEN"; OTHER_ID="$CUSTOMER_ID"
GOOD="The product arrived on time and works very well."

# --- off by default -----------------------------------------------------------------------------
api_as "" GET $SF/settings
expect_jq "reviews_enabled is false by default" '.reviews_enabled == false'
api_as "" GET "$SF/products/$SLUG/reviews"
expect_status "public list is 404 while reviews are off" 404
api_as "$BUYER" GET "$SF/products/$SLUG/reviews/eligibility"
expect_jq "eligibility says disabled" '.enabled == false and .eligible == false and .reason == "disabled"'
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "creating is refused while reviews are off" 404
api_as "" GET "$SF/products/$SLUG"
expect_jq "product has no rating while off" '.avg_rating == null and .review_count == 0'

set_reviews true
expect_status "owner turns reviews on" 2??
expect_jq "the setting is saved" '.reviews_enabled == true'

# --- who can write -------------------------------------------------------------------------------
api_as "" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "not signed in: 401" 401
api_as "" GET "$SF/products/$SLUG/reviews/eligibility"
expect_status "eligibility needs a customer token: 401" 401
api_as "$BUYER" GET "$SF/products/$SLUG/reviews/eligibility"
expect_jq "signed in without a purchase is not eligible" '.enabled == true and .eligible == false and .reason == "not_purchased"'
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "signed in without a purchase: 403" 403

buy "buyer-$SUF@harness.test" "$BUYER" pending_payment || exit 2
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "an order still waiting payment does not count: 403" 403
set_status "$ORDER_ID" paid
api_as "$BUYER" GET "$SF/products/$SLUG/reviews/eligibility"
expect_jq "a paid physical product is not reviewable yet" '.eligible == false and .reason == "not_purchased"'
set_status "$ORDER_ID" shipped
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "a shipped one is not either: 403" 403
set_status "$ORDER_ID" delivered
api_as "$BUYER" GET "$SF/products/$SLUG/reviews/eligibility"
expect_jq "with a delivered order the customer is eligible" '.eligible == true and .reason == "ok"'

api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 6 "$GOOD")"
expect_status "rating 6 is refused" 400
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 0 "$GOOD")"
expect_status "rating 0 is refused" 400
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "short")"
expect_status "a too short text is refused" 400
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 'Nice <script>alert(1)</script> product')"
expect_status "HTML in the text is refused" 400

api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 4 "$GOOD")"
expect_status "a buyer can review" 2??
REVIEW="$(jqb '.id // empty')"
expect_jq "the new review is pending" '.status == "pending" and .rating == 4'
api_as "$BUYER" POST "$SF/products/$SLUG/reviews" "$(review_body 5 "$GOOD")"
expect_status "a second review of the same product: 409" 409

# --- pending is not public -----------------------------------------------------------------------
api_as "" GET "$SF/products/$SLUG/reviews"
expect_jq "a pending review is not public" '.total == 0 and (.items | length) == 0 and .summary.count == 0'
api_as "" GET "$SF/products/$SLUG"
expect_jq "no rating on the product yet" '.avg_rating == null and .review_count == 0'

# --- photos --------------------------------------------------------------------------------------
upload "$BUYER" "$REVIEW" "$TMP/fake.jpg"
expect_status "a file that is not an image is refused, whatever its name" 4??
upload "$BUYER" "$REVIEW" "$TMP/big.png"
expect_status "an image over 5 MB is refused" 4??
upload "$OTHER" "$REVIEW" "$TMP/photo.png"
expect_status "another customer cannot add a photo" 404
upload "$BUYER" "$REVIEW" "$TMP/photo.png"
expect_status "a PNG is accepted" 2??
expect_jq "the review has one photo" '.images | length == 1'
PNG_URL="$(jqb '.images[0].url')"
upload "$BUYER" "$REVIEW" "$TMP/photo.jpg"
expect_status "a JPEG is accepted" 2??
JPG_URL="$(jqb '.images[0].url')"
upload "$BUYER" "$REVIEW" "$TMP/photo.png"
expect_status "a third photo is accepted" 2??
upload "$BUYER" "$REVIEW" "$TMP/photo.png"
expect_status "a fourth photo is refused" 400
if [ -n "$PNG_URL" ]; then
  curl -sS -m 30 "$BASE_URL$PNG_URL" -o "$TMP/stored.png"
  if grep -q SECRETGPS "$TMP/stored.png"; then fail "the stored PNG still has its text chunk"; else pass "metadata is removed from the stored PNG"; fi
  [ "$(head -c 4 "$TMP/stored.png" | tail -c 3)" = PNG ] && pass "the stored file is still a PNG" || fail "the stored file is not a PNG"
fi

# --- moderation, ownership -----------------------------------------------------------------------
api GET "/api/v1/admin/reviews?status=pending"
expect_jq "admin sees it pending with counts" '.counts.pending >= 1 and (.items | map(.id) | index("'"$REVIEW"'") != null)'
api_as "$OTHER" GET /api/v1/admin/reviews
expect_status "a customer token cannot open the admin reviews" 401
api_as "$OTHER" PATCH "$SF/reviews/$REVIEW" '{"body":"Trying to change the review of someone else"}'
expect_status "a customer cannot edit another one's review" 404
api_as "$OTHER" DELETE "$SF/reviews/$REVIEW"
expect_status "a customer cannot delete another one's review" 404

api POST "/api/v1/admin/reviews/$REVIEW/moderate" '{"status":"approved"}'
expect_status "the owner approves" 2??
api POST "/api/v1/admin/reviews/$REVIEW/moderate" '{"status":"approved"}'
expect_status "approving twice is refused" 400
api POST "/api/v1/admin/reviews/$REVIEW/reply" '{"reply":"Thank you for the kind words."}'
expect_status "the owner replies" 2??
api_as "" GET "$SF/products/$SLUG/reviews"
expect_jq "the approved review is public with the right summary" '.total == 1 and .summary.count == 1 and .summary.average == 4 and .summary.histogram["4"] == 1 and .summary.histogram["5"] == 0'
expect_jq "the author is a first name and an initial, with no e-mail" '.items[0].author == "Harness C." and (tostring | test("harness.test") | not)'
expect_jq "the public review has photos and the reply" '(.items[0].images | length) == 3 and .items[0].owner_reply == "Thank you for the kind words."'
api_as "" GET "$SF/products/$SLUG"
expect_jq "the product carries avg_rating and review_count" '.avg_rating == 4 and .review_count == 1'
api_as "" GET "$SF/products?search=Reviewed%20$SUF"
expect_jq "the product list carries them too" '[.items[] | select(.slug == "'"$SLUG"'")][0] | .avg_rating == 4 and .review_count == 1'

api_as "$BUYER" PATCH "$SF/reviews/$REVIEW" '{"rating":5,"body":"Updated: after a month it still works very well."}'
expect_status "the author edits the review" 2??
expect_jq "the edit sends it back to pending" '.status == "pending" and .rating == 5'
api_as "" GET "$SF/products/$SLUG/reviews"
expect_jq "an edited review is hidden until approved again" '.total == 0'
api POST "/api/v1/admin/reviews/$REVIEW/moderate" '{"status":"approved"}'
api_as "" GET "$SF/products/$SLUG"
expect_jq "average follows the new rating" '.avg_rating == 5 and .review_count == 1'

api POST "/api/v1/admin/reviews/$REVIEW/moderate" '{"status":"rejected"}'
expect_status "the owner rejects" 2??
api_as "" GET "$SF/products/$SLUG/reviews"
expect_jq "a rejected review is hidden" '.total == 0 and .summary.count == 0'
api_as "" GET "$SF/products/$SLUG"
expect_jq "a rejected review leaves no rating" '.avg_rating == null and .review_count == 0'
api GET /api/v1/admin/audit-logs
expect_jq "moderation is in the audit log" '(tostring | test("review.moderate"))'

# --- a draft product exposes nothing -------------------------------------------------------------
api POST "/api/v1/admin/reviews/$REVIEW/moderate" '{"status":"approved"}'
api PUT "/api/v1/admin/products/$PID" '{"status":"draft"}'
api_as "" GET "$SF/products/$SLUG/reviews"
expect_status "a draft product has no public reviews" 404
api PUT "/api/v1/admin/products/$PID" '{"status":"active"}'

# --- MCP -----------------------------------------------------------------------------------------
api POST /api/v1/admin/ai/tokens '{"name":"reviews-harness","scopes":["reviews"]}' 2>/dev/null
MCP_TOKEN="$(jqb '.token // empty')"
if [ -n "$MCP_TOKEN" ]; then
  mcp() { api_as "$MCP_TOKEN" POST /api/v1/mcp "$(jq -nc --arg n "$1" --argjson a "${2:-{\}}" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$n,arguments:$a}}')"; }
  mcp list_reviews '{"status":"approved"}'
  expect_jq "MCP list_reviews works with the reviews scope" '.result.isError == false and (.result.content[0].text | test("'"$REVIEW"'"))'
  mcp moderate_review "$(jq -nc --arg i "$REVIEW" '{id:$i,status:"rejected"}')"
  expect_jq "MCP moderate_review works" '.result.isError == false'
  mcp list_products
  expect_jq "a reviews-only token cannot use other tools" '.error.code == -32003'
else
  skip "MCP token creation is not available here"
fi

# --- erasure -------------------------------------------------------------------------------------
buy "other-$SUF@harness.test" "$OTHER" delivered || exit 2
api_as "$OTHER" POST "$SF/products/$SLUG/reviews" "$(review_body 3 "$GOOD")"
expect_status "a second customer reviews" 2??
OTHER_REVIEW="$(jqb '.id // empty')"
upload "$OTHER" "$OTHER_REVIEW" "$TMP/photo.png"
expect_status "with a photo" 2??
OTHER_URL="$(jqb '.images[0].url')"
api POST "/api/v1/admin/reviews/$OTHER_REVIEW/moderate" '{"status":"approved"}'
api GET "/api/v1/admin/reviews?product_id=$PID"
expect_jq "the review is listed before erasure" '.items | map(.id) | index("'"$OTHER_REVIEW"'") != null'
api POST "/api/v1/admin/customers/$OTHER_ID/anonymize"
expect_status "the customer is anonymized" 2??
api GET "/api/v1/admin/reviews?product_id=$PID"
expect_jq "their review is gone" '.items | map(.id) | index("'"$OTHER_REVIEW"'") == null'
if [ -n "$OTHER_URL" ]; then
  code="$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL$OTHER_URL")"
  [ "$code" = 404 ] && pass "their photo file is deleted (HTTP 404)" || fail "their photo is still served (HTTP $code)"
fi

# --- limits (last: they use up the allowance of this address) ------------------------------------
limited=0
for i in $(seq 1 30); do
  api_as "$BUYER" PATCH "$SF/reviews/$REVIEW" '{"title":"Limit test"}'
  [ "$STATUS" = 429 ] && { limited=1; break; }
done
[ "$limited" = 1 ] && pass "repeated edits end in HTTP 429 (after $i)" || fail "no rate limit after 30 edits"
upload "$BUYER" "$REVIEW" "$TMP/photo.png"
limited=0
for i in $(seq 1 40); do
  upload "$BUYER" "$REVIEW" "$TMP/fake.jpg"
  [ "$STATUS" = 429 ] && { limited=1; break; }
done
[ "$limited" = 1 ] && pass "repeated uploads end in HTTP 429 (after $i)" || fail "no rate limit after 40 uploads"

api DELETE "/api/v1/admin/reviews/$REVIEW"
expect_status "the owner deletes a review" 2??
finish
