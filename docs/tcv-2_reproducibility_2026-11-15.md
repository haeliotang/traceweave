<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# TCV-2: reproduction record (2026-11-15)

This record lets someone who did not build the change check the same inputs. It does **not** claim
independent review; the commits below are local and were not externally reproduced.

## Pinned state

| Item | Value |
| --- | --- |
| `main` (local) | `21eb255677bc466a2323ebc23e97b10180405b40` |
| Track B branch (pushed) | `c0a2be5565cb0c31280c490683781c198c6132aa` |
| `origin/main` at check | `b9d3752c450d709777526146dd33d72267b91e11` |
| Draft PR | #1, draft, head `c0a2be5`, not merged |
| rustc | `1.94.0 (4a4ef493e 2026-03-02)` |
| cargo | `1.94.0 (85eff7c80 2026-01-15)` |
| `Cargo.lock` SHA-256 | `f54713ffa1ed102db7aab9f1791aee5d335b04a23dc5e7852ebb0ba4b6c7eff7` |
| debug binary SHA-256 | `71e757b7edfc4c0ec3072dcf57fa02a6fc15faaaba779d312abc4275ffa7384f` |

Unpushed local commits: `f04a362`, `1d117df`, `b6de406`, `21eb255`, and the freeze commit `f589e35`
(this record). The TLS/TRPT code is in these commits, so an external reviewer cannot yet see it on
GitHub.

Update 2026-12-24: these five commits are now on `origin/main`. The table and the paragraph above
describe the state on 2026-11-15 and are kept as recorded.

## Commands

```sh
# portable + node tests
cd agent_os/portable && CARGO_HOME=../.cargo-home cargo test --locked
cd ../node && CARGO_HOME=../.cargo-home cargo test --locked

# full sweep: tests, three demos, Java TWPH3 vector, optional
agent_os/scripts/portable_verify_all.sh /tmp/tcv-sweep

# docs
python3 -m unittest agent_os.tests.test_doc_links

# license compliance
reuse lint
```

Expected: portable **39**, node **128**, demos PASS, Java TWPH3 PASS, REUSE 2104/2104. The aggregate
count is not a security metric.

## Receipts and digests

| Receipt | SHA-256 |
| --- | --- |
| `agent_os/build/verify-sweep33-20261115/receipt.json` | `690fc25c94d9ba3671967ee992aca5b09ca6dcecd12b1e6e22a3a76f5d51c131` |
| `agent_os/build/trpt-adversarial-20261115/receipt.json` | `1c206a23eb330ab937963a802a5214267a12cf59695e6f5293f658d792c6a7d3` |
| `agent_os/build/trpt-tls-20261114/receipt.json` | `639b65fb1a33cf03d5568c38296ddf23235d715d0bf515010e517cfc04899be6` |
| `agent_os/build/trackb-conflict-20261114/receipt.json` | `2dfa02586e6d2bbb62d708436e3678863e6d203534d331963df841d33b96c924` |
| `agent_os/build/trackb-migration-20261114/receipt.json` | `1760dc49f2be2460e9f1cb14ee7fb49de27442c8d0042815305d44051a66871d` |

## Negative expectations to re-run

| Command | Expected |
| --- | --- |
| `cargo test trpt_rejects_a_request_carried_to_another_connection` | pass; server 403 `channel binding mismatch` |
| `cargo test trpt_rejects_replays_across_restarts_and_old_timestamps` | pass; restart replay 403 `nonce replay`; old request 403 timestamp |
| `cargo test trpt_rechecks_revocation_on_every_request` | pass; 403 `revoked` |
| `cargo test trpt_tls_rejects_an_unregistered_client` | pass; handshake/request rejected |
| `cargo test import_refuses_to_regress_completed_steps` | pass; default refusal, conflict only with `--accept-incoming true` |
| `cargo test trpt_closes_the_connection_after_one_request` | pass; second request is not served |

## Limits of this record

- No independent reviewer has re-run it; all evidence is local.
- Android device evidence is synthetic and was produced on a Pixel 6a; the APK used a throwaway key.
- No two-physical-host run; see `docs/trpt_two_host_runbook_2026-11-15.md`.
- No real 0.1.5 database migration; see `docs/proof_trackb_schema_migration_2026-11-14.md`.
- The debug binary digest will change on rebuild; use `Cargo.lock` and commit hashes for identity.
