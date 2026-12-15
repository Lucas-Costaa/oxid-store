#!/usr/bin/env bash
# Runs every scenario against the running harness and prints a summary. Exit 1 when one fails.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
failed=0
for name in no-plugin affiliate-products coupon-scope customer-isolation draft-preview payment-plugin shipping-plugin installments coupon-first-order social-login reviews guest-orders marketing-opt-in uploads plugin-read plugin-outbound order-invoices; do
  echo "=== $name"
  if ! bash "$HERE/$name.sh"; then failed=$((failed + 1)); echo "=== $name FAILED"; fi
done
[ "$failed" -eq 0 ] && echo "all scenarios ok" || { echo "$failed scenario(s) failed"; exit 1; }
