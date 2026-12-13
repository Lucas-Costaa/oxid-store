# Harness Outbound

Fake `integration` plugin for `scripts/harness/scenarios/plugin-outbound.sh`. It reads nothing and
calls the URL sent to its webhook. The extra manifests are the same code in newer versions: one adds
a host, one is used to fail `self_test`, one asks for a host pattern and must be refused.
