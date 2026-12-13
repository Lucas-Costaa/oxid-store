#!/usr/bin/env bash
# Upload size limits: a file above the 2 MB default of the server but within the limit of the route
# is accepted, and a file above that limit is refused with a message that says the maximum.
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has 'controllers::upload' || skip_scenario "this checkout has no per-route upload limits"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/oxid-uploads.XXXXXXXX")"
trap 'rm -rf "$TMP"' EXIT

MB=$((1024 * 1024))
# filler FILE MEGABYTES: random bytes, so a ZIP cannot shrink them.
filler() { head -c $(($2 * MB)) /dev/urandom > "$1"; }
filler "$TMP/photo.png" 3
filler "$TMP/big-image.png" 11
filler "$TMP/plugin.oxid" 3
filler "$TMP/huge.zip" 51
filler "$TMP/asset.bin" 3
printf '<!doctype html><title>harness theme</title>' > "$TMP/index.html"
# A new slug on each run: the store refuses other content under a version it already has.
python3 -I - "$TMP" "harness-upload-$SUF" <<'PY'
import json, sys, zipfile
tmp, slug = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(tmp + "/theme.zip", "w") as z:
    z.write(tmp + "/index.html", "index.html")
    z.write(tmp + "/asset.bin", "asset.bin")
    z.writestr("theme.json", json.dumps({"slug": slug, "name": "Harness upload", "version": "1.0.0"}))
PY

# too_large DESCRIPTION MEGABYTES: the last upload was refused and says the maximum.
too_large() {
  expect_status "$1 is refused" 413
  expect_jq "$1 says the maximum of $2 MB" ".description | contains(\"maximum is $2 MB\")"
}

api_upload /api/v1/admin/storefront/theme/upload "$TMP/theme.zip"
expect_status "theme of 3 MB is accepted" 200
api DELETE /api/v1/admin/storefront/theme
api_upload /api/v1/admin/storefront/theme/upload "$TMP/huge.zip"
too_large "theme of 51 MB" 50

for path in inspect upload; do
  api_upload "/api/v1/admin/plugins/$path" "$TMP/plugin.oxid"
  # Random bytes are not a package: what matters is that the body was read.
  expect_jq "plugin $path reads a 3 MB package" '.description | (contains("multipart") or contains("maximum")) | not'
  api_upload "/api/v1/admin/plugins/$path" "$TMP/huge.zip"
  too_large "plugin $path of 51 MB" 50
done

api_upload /api/v1/admin/media/upload "$TMP/photo.png"
expect_status "library image of 3 MB is accepted" 200
api_upload /api/v1/admin/media/upload "$TMP/big-image.png"
too_large "library image of 11 MB" 10

mk_product "Upload $SUF" 1000 1
api_upload "/api/v1/admin/products/$PRODUCT_ID/images" "$TMP/photo.png"
expect_status "product image of 3 MB is accepted" 200
api_upload "/api/v1/admin/products/$PRODUCT_ID/images" "$TMP/big-image.png"
too_large "product image of 11 MB" 10

api POST /api/v1/admin/ai/tokens "$(jq -nc --arg n "uploads-$SUF" '{name:$n,scopes:["catalog"]}')"
MCP_TOKEN="$(jqb '.token // empty')"
ADMIN_SAVED="$API_TOKEN"; API_TOKEN="$MCP_TOKEN"
api_upload /api/v1/mcp/media "$TMP/big-image.png"
too_large "MCP image of 11 MB" 10
API_TOKEN="$ADMIN_SAVED"

finish
