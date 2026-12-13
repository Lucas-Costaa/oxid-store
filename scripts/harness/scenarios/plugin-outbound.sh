#!/usr/bin/env bash
# Data leaving the store: a plugin with `read` reaches only the approved hosts, every request is
# logged by destination and size, and a new version that fails its self_test does not replace the
# running one. The "outside host" is the harness core itself, as 127.0.0.1 and as localhost.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/_init.sh"

core_has 'plugin_outbound_log' || skip_scenario "this checkout has no outbound request log"
B="$HARNESS_ROOT/scripts/harness/.build"
for p in harness-outbound harness-outbound-v2 harness-outbound-v3 harness-outbound-wildcard; do
  [ -f "$B/$p.oxid" ] || skip_scenario "$p.oxid not built (run scripts/harness/plugins/build.sh; needs docker)"
done
PORT="${BASE_URL##*:}"
A="/api/v1/admin/plugins/harness-outbound"
call_out() { # HOST
  api_as "" POST /api/v1/webhooks/plugins/harness-outbound \
    "$(jq -nc --arg u "http://$1:$PORT/_health?token=harness-secret-query" '{url:$u}')"
}

remove_all_plugins
api GET "/api/v1/admin/plugins/nothing-here/outbound"
expect_status "no plugin: the log of an unknown plugin is 404" 404

api_upload /api/v1/admin/plugins/upload "$B/harness-outbound-wildcard.oxid"
expect_status "a plugin with read and a host pattern is refused" 400

api_upload /api/v1/admin/plugins/upload "$B/harness-outbound.oxid"
expect_status "the plugin installs" 2??
call_out 127.0.0.1
expect_status "plugin off: its webhook does not run" 4??
api PATCH "$A/toggle" '{"is_active":true}'
expect_status "turning it on approves its hosts" 2??

call_out 127.0.0.1
expect_status "an approved host is reached" 200
call_out localhost
expect_status "a host outside the list is refused" 4?? 5??

api_upload /api/v1/admin/plugins/upload "$B/harness-outbound-v2.oxid"
expect_status "the update that adds a host installs" 2??
expect_jq "and waits for a new approval" '.version == "0.2.0" and .is_active == false'
call_out localhost
expect_status "before the approval nothing runs" 4??
api PATCH "$A/toggle" '{"is_active":true}'
expect_status "the owner approves the new host" 2??
call_out localhost
expect_status "the new host is reached after the approval" 200

api PUT "$A/config" '{"fail_self_test":"yes"}'
expect_status "the next self_test is set to fail" 2??
api_upload /api/v1/admin/plugins/upload "$B/harness-outbound-v3.oxid"
expect_status "a version whose self_test fails is refused" 400
api GET "$A"
expect_jq "the running version stays, still on" '.version == "0.2.0" and .is_active == true'
call_out 127.0.0.1
expect_status "and keeps working" 200
api PUT "$A/config" '{"fail_self_test":"no"}'
api_upload /api/v1/admin/plugins/upload "$B/harness-outbound-v3.oxid"
expect_jq "a version whose self_test passes replaces it, without a new approval" '.version == "0.3.0" and .is_active == true'

api GET "$A/outbound"
expect_status "the log is readable" 200
expect_jq "sent requests are logged by destination and size" \
  '.destinations | map(select(.host=="127.0.0.1")) | .[0] | .requests >= 2 and .request_bytes > 0 and .blocked == 0 and .failed == 0'
expect_jq "the refused request is in the log as blocked" '.destinations | map(select(.host=="localhost")) | .[0].blocked >= 1'
expect_jq "no path, query or body in the log" '(tostring | (contains("harness-secret") or contains("_health"))) | not'
api_as "" GET "$A/outbound"
expect_status "the log needs an admin" 401

remove_all_plugins
finish
