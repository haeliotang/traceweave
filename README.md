<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="agent_os/branding/traceweave-mono-dark.svg">
    <img src="agent_os/branding/traceweave-mono.svg" width="96" height="98" alt="Traceweave — Many traces, one thread">
  </picture>
</p>

# Traceweave

> A personal computing substrate: one continuous identity, memory, tasks, grants and action
> history that belong to the person. Devices are replaceable terminals; models are replaceable
> execution engines. An open architecture designed and maintained by **Inceptless**.

[English](README.md) | [中文](README.zh-CN.md)

See [CHANGELOG.md](CHANGELOG.md) for what changed between releases.

> **Prototype, not production software.** Expect missing pieces, rough edges and breaking changes before 1.0.

[![License: AGPL-3.0-or-later](https://img.shields.io/badge/License-AGPL--3.0--or--later-blue.svg)](https://www.gnu.org/licenses/agpl-3.0.html)
[![Hardware Validation: Google Pixel 6a](https://img.shields.io/badge/Hardware-Google_Pixel_6a_(Tensor_G1)-059669.svg)]()
[![Platform: GrapheneOS Pixel 6a test device](https://img.shields.io/badge/Platform-GrapheneOS_Pixel_6a-0284C7.svg)]()
[![Runtime: Rust and Android app prototype](https://img.shields.io/badge/Runtime-Rust_%2B_Android_Prototype-0D9488.svg)]()
[![Security: Prototype, not certified](https://img.shields.io/badge/Security-Prototype_Not_Certified-475569.svg)]()
[![Device checks: Dated receipts](https://img.shields.io/badge/Device_checks-Dated_receipts-16A34A.svg)](docs/agent_os_model_document_acceptance.md)


---

## Portable Substrate at a glance (2026-11-14)

Track B extracts the personal computing core out of Android instead of adding more app features.
It is a headless, cross-platform Rust node with the same state semantics on macOS and Linux.

| Layer | What exists today |
| :--- | :--- |
| **PC-0 portable core** | canonical state v6, vector-clock memories with tombstones, task checkpoints, effect records, policy merge, SHA-256 audit chain |
| **PC-1 reference node** | headless CLI, hybrid ML-DSA-65 + P-256 device identity, signed/sealed handoffs, loopback HTTP serve/sync, pinned device/identity/audit-head, effect reconciliation |
| **PC-2 identity & recovery** | personal identity root separate from device keys, device enrollment/revocation, encrypted recovery that keeps history but drops grants |
| **PC-3 task continuity** | checkpoints resume on another node without replaying external effects; a changed model needs its own grant |
| **Proof H** | Android → macOS continuity passed (real Pixel archive, Keystore-signed handoff) |
| **Proof 1** | still `BLOCKED_BY_HARDWARE` — it needs a second physical Android device |

Run the whole thing with `agent_os/scripts/portable_verify_all.sh` (tests plus three demos), and read
[the phase summary](docs/portable_substrate_phase_summary_2026-11-14.md) for a one-page orientation,
[the status matrix](docs/portable_substrate_status_2026-11-14.md) for what is proven, simulated, or
still missing, or [the next-steps report](docs/portable_substrate_next_steps_2026-11-14.md) for the
short version and the bounded follow-ups. Track A (0.1.5) stays frozen. The branch `security/pqc-migration` changes the database schema,
the archive format and the sync protocol; see [the migration report](security/PQC-MIGRATION-REPORT.md).

## 0. Download and Install

Every published build is a **development-key side load**, not a store build and not a production signing identity.

1. Open the [latest release](https://github.com/haeliotang/traceweave/releases/latest).
2. Download `traceweave-<version>.apk` and `SHA256SUMS` from the same release.
3. Check the download:

   ```bash
   shasum -a 256 -c SHA256SUMS --ignore-missing
   ```

   This finds a damaged download only. `SHA256SUMS` comes from the same page as the APK, so whoever
   can replace one can replace both.
4. **Before a first install, compare the signing certificate. This step is required.** `apksigner`
   is part of the Android build-tools.

   ```bash
   apksigner verify --print-certs traceweave-<version>.apk
   ```

   There must be one signer, and its certificate SHA-256 digest must be
   `9effee32f57b35c256529e97cd8db435813e84025d48601c00770b6adf95a6db`, the development key. If it
   is anything else, do not install. For later updates Android itself refuses another signer.

   Releases so far, up to 0.1.4, have **no signed release manifest**. The certificate is the only
   proof of origin, it is classical, and its fingerprint is published in this repository only. The
   tool for signed manifests exists, the release key does not yet; see
   [the release process](docs/agent_os_release_process.md).
5. Install with `adb install -r traceweave-<version>.apk`, or copy it to the device and open it.
6. **Do not downgrade — the data schema only moves forward.** The mapping is exact, not approximate:

   | Release | Database schema |
   | :--- | :--- |
   | 0.1.0 – 0.1.3 | 13 |
   | 0.1.4 | 17 |
   | this branch, not released | 21 |

   An older APK refuses to open a newer database (`onUpgrade` has no path and `onDowngrade`
   throws). Archives only move forward too: a build of this branch writes archive format `TAOS4`,
   which 0.1.x cannot read. **Before you upgrade, export an archive with the old version** and keep
   it with the old APK. It is the only way back, and it does not contain anything newer.

**Permissions the app can request:** `INTERNET` (optional cloud planning, only after a per-request
preview), `RECORD_AUDIO` (voice input, only while you hold the mic), `POST_NOTIFICATIONS`
(approval and capsule notifications), `SYSTEM_ALERT_WINDOW` / `HIDE_OVERLAY_WINDOWS` (the floating
capsule), `BIND_ACCESSIBILITY_SERVICE` (opt-in screen reading for the voice/vision flows),
`BLUETOOTH_*` (optional pairing helpers), `RECEIVE_BOOT_COMPLETED` (re-scheduling the sync job),
and the signature-protected Edge provider permissions. Nothing is uploaded unless you configure a
cloud endpoint and approve the exact payload.

## 1. Executive Summary

Traceweave is building a **device-independent personal computing substrate**: one continuous
personal identity, memory, task state, grants and action history that belong to the person.
Devices are replaceable terminals; models are replaceable execution engines.

Traditional systems tie identity, memory and agency to application silos, one operating system
and one cloud provider. Traceweave's answer is a portable substrate with explicit ports for
device, model and capability adapters.

The current repository is an **Android-hosted prototype** of that substrate, not the portable
core itself: identity lives in Android Keystore, state in a Java/SQLite layer, policy in Binder
permissions and execution in Android services. The next research line extracts the substrate
from Android — see [docs/portable_substrate_positioning_2026-11-13.md](docs/portable_substrate_positioning_2026-11-13.md) —
and runs in parallel with the frozen 0.1.5 release gate. Portable user ownership and
cryptographic control are not yet end-to-end guarantees across every subsystem.

<p align="center">
  <img src="docs/assets/screen_home_light_en.png" alt="Home screen in light mode" width="240" />
  <img src="docs/assets/screen_home_dark_en.png" alt="Home screen in dark mode" width="240" />
  <img src="docs/assets/screen_task_detail_en.png" alt="A task with its steps and audit trail" width="240" />
  <br />
  <img src="docs/assets/screen_memory_vault_en.png" alt="Encrypted memory vault" width="240" />
  <img src="docs/assets/screen_audit_log_en.png" alt="Audit log with tamper check" width="240" />
  <img src="docs/assets/screen_model_en.png" alt="On-device model page" width="240" />
  <br />
  <sub>Pixel 6a, 0.1.0 build: home (light and dark), a task page, the memory vault, the audit log with its tamper check, and the model page.</sub>
</p>

---

## 2. Layered Target Architecture

Traceweave is organized as a portable substrate plus replaceable adapters, not as one app:

```
+---------------------------------------------------------------------+
|                    PERSONAL COMPUTING SUBSTRATE                     |
|  personal identity · persistent state · policy governance ·        |
|  auditable execution (the part that belongs to the person)          |
+---------------------------------------------------------------------+
        ^                    ^                      ^
        |                    |                      |
+---------------+    +---------------+      +-----------------+
| Device        |    | Model         |      | Capability      |
| adapters      |    | adapters      |      | adapters        |
| Android (now) |    | local GGUF    |      | files           |
| macOS (next)  |    | cloud API     |      | apps            |
| iOS (later)   |    | any provider  |      | sensors         |
+---------------+    +---------------+      +-----------------+
```

Current status:

- the substrate is implemented **inside the Android prototype** — this is a hosting choice, not
  the architecture; a standalone portable core does not exist yet;
- device adapters exist only for Android; a macOS reference node is the next milestone;
- model adapters exist as a deterministic rule planner, an optional user-imported GGUF model and
  an optional cloud endpoint;
- capability adapters are Android Binder services behind explicit, time-boxed grants.

### 2.1 Portable Substrate roadmap (started 2026-11-13)

| Workstream | Deliverable | Needs a second Android phone |
| :--- | :--- | :--- |
| **PC-0 portable core** | Started: [`agent_os/portable/`](agent_os/portable) — records, policy, checkpoints, audit, canonical state format v6 with identity, golden bytes, parity with the existing Rust core, identity + revocation + recovery simulation | No |
| **PC-1 reference node** | **Now:** state version 6, handoff format `TWPH4`, pull protocol TRPT 2; older formats are read by `migrate` only ([formats](security/CRYPTO-ARCHITECTURE.md)). **History**, with the formats of that time: [`agent_os/node/`](agent_os/node) — headless one-shot node, hybrid ML-DSA-65 + P-256 device identity (file, macOS Keychain or non-exportable Keychain key via key agent), encrypted state exchange, post-restart recovery, recovery-secret rebuild, Agent Sessions, Linux Secret Service backend (verified on Linux), Android archive extraction, sealed signed handoffs, task-step export, end-to-end PC-3 with HTTP effects and capability negotiation, clipboard, Reminders, Calendar, local Ollama models, model-generated plans, plan execution with per-step payloads, canonical state v3, Android v3 handoffs, Argon2id envelopes, signed external adapters, Android step continuation, revocation-enforced imports, model-backed Android synthesis with scope-selected models with node-level strict synthesis, state-carried policies (v4), Android v5 handoffs with a policy option, real note reading, model allowlists, tombstones, two-way task continuity, import previews, audit inspection, signed audit segments, node summaries, deduplicated foreign audit segments, unresolved-effect and step-regression import guards with canonical conflict records (v5), adapter allowlists, policy history, TWPH3 Argon2id handoffs, offline envelope/handoff verification, TWPH1 signing, three-node coordination, mailbox sync, loopback HTTP transport, recovery drill, private passphrase/token sources, labeled multi-token serve, token-device binding, signed HTTP challenges, serving timeouts, body caps, concurrency, a shared node lock, reproducible HTTP audit and protocol negotiation, a connection cap and recovery checks, sealed HTTP pushes, clear errors and sealed recovery, richer status, remote head pinning, allowlist merge, adapter denies, policy-unset tombstones, policy summaries, effect reconciliation counts, HTTP pending view, protocol discovery, client checks and separated identity fingerprints, preview identity checks, identity pinning, pin files, pin validation and versioned pins, signed pin files and state-hash pins, an isolated Android TWPH3 device round-trip with synthetic data, handoff timestamp guards and pin max-age, a one-command continuity demo (`agent_os/scripts/portable_continuity_demo.sh`); **Proof H v1–v12 passed**: real Pixel archive migration, Keystore-signed handoff, real-data signing, production-device-key signing, task continuation, and strict-synthesis Android v5 states verified on macOS ([record](docs/proof_h_heterogeneous_2026-11-13.md)) | No |
| **PC-2 identity & recovery** | Design + host simulation: [portable_identity_recovery_design_2026-11-13.md](docs/portable_identity_recovery_design_2026-11-13.md) — PRS-rooted personal identity, device enrollment/revocation/rotation, recovery that clears grants, identity in the canonical envelope (10 identity/state tests) | Design and simulation only |
| **PC-3 task continuity** | Started: [`agent_os/node/`](agent_os/node) task commands — resume across devices, reconcile unknown effects, never replay a succeeded effect, re-authorize on the receiving device; a **real `file.write`** effect ran exactly once, and an **engine swap** (native vs openssl) kept task identity/history with per-engine grants ([record](docs/pc3_task_continuity_2026-11-14.md)) | Real capability + engine swap; LLM inference still out of scope |

PC-2's identity boundary is designed before PC-1 ports code. The full plan, acceptance criteria
and the new **Proof H** (Android ↔ macOS memory continuity) are in
[docs/portable_substrate_positioning_2026-11-13.md](docs/portable_substrate_positioning_2026-11-13.md).

Two tracks keep the release honest: **Track A** is the frozen 0.1.5 release candidate — it only
accepts fixes for critical Proof 1 defects and its acceptance stays `BLOCKED_BY_HARDWARE` until
two Android devices run it; **Track B** is the Portable Substrate research line ([architecture](docs/portable_substrate_architecture_2026-11-14.md), [status](docs/portable_substrate_status_2026-11-14.md)), which must not
change the release status. The database and wire protocol are frozen for 0.1.5 only; the branch
`security/pqc-migration` replaces both.

---

## 3. Subsystem Specifications

| Subsystem | Primary Implementation | Standards & Specifications | Key Engineering Metrics |
| :--- | :--- | :--- | :--- |
| **Portable substrate (target)** | Platform-neutral Rust core; records, policy and checkpoints | Design in [portable_substrate_positioning_2026-11-13.md](docs/portable_substrate_positioning_2026-11-13.md) | Not extracted yet; no standalone build |
| **Android device adapter (current prototype)** | Java Android APK, tested on Android 17 | Android app sandbox and explicit user approvals | No OS image, latency, or battery-life guarantee |
| **Traceweave Runtime** | Rust 2021, C-ABI JNI | Experimental native core; the Rust daemon and its IPC runtime are disabled |
| **Local planner and Rust core** | Rule planner in the APK; optional user-imported GGUF model; Rust components remain experimental | No model is bundled; the app can run a user-selected model file | No throughput benchmark claimed |
| **App data and archive** | Android Keystore AES-GCM; passphrase-encrypted archive | Archive format versioned; not independently audited | No zero-knowledge or hardware-backing guarantee |
| **Traceweave protocol** | JSON schemas, Android Binder, experimental Rust sync | Daemon IPC is disabled | Manual pairing + sync ships in the app. The released version, with the old protocol, was validated on two installs of one device; protocol 2 on this branch has run on a computer only. **Single-writer assumption**: merge is tombstone-first vector-clock; two devices editing the same memory at once is unverified. Cross-device sync is unverified. The sync seed is wrapped by a non-exportable Keystore key |
| **Traceweave Research** | Python research package | Recurrence and dynamical-systems methods | Research metrics require their own reproducible evidence |

---

## 4. Current Android Adapter Mapping

The substrate ports exist only implicitly today. The current Android prototype implements each
concern in Android-specific machinery, which is exactly what PC-0 and PC-1 must replace:

```
+=========================================================================================+
|              PORTABLE SUBSTRATE (target; currently hosted inside Android)               |
|  identity port  |  state port  |  policy port  |  audit port                           |
+=========================================================================================+
          |                |               |                |
          v                v               v                v
+-----------------------------------------------------------------------------------------+
|                         ANDROID DEVICE ADAPTER (current prototype)                     |
|  Hybrid device key  | Java AgentStore + Android SQLite | CapabilityBroker + Binder      |
|  Audit hash chain + Keystore anchor | JobScheduler execution | Android View UI          |
+-----------------------------------------------------------------------------------------+
          |
          | Rust JNI boundary (sync, envelopes, signatures; agentosd is disabled)
          v
+-----------------------------------------------------------------------------------------+
|  Rust components: post-quantum TLS 1.3 sync, hybrid signatures, task journal,           |
|  causal memory merge, agent-IR passes (all experimental, not a running daemon)          |
+-----------------------------------------------------------------------------------------+
```

What is still missing for portability:

- personal identity separate from the hardware-backed device key (PC-2);
- a canonical, platform-neutral record format shared by Android and the portable core (PC-0);
- policy evaluation inside the substrate instead of Android permission plumbing (PC-0);
- a portable audit anchor instead of a Keystore MAC (PC-0/PC-2);
- a task checkpoint schema independent of JobScheduler (PC-3).

---

## 5. Capability Approval and Privacy Boundaries

### 5.1 Just-In-Time (JIT) Authorization Gate
The Android Broker mediates the prototype's registered capabilities. A request is bound to a caller UID, package, task, capability, and scope. For cross-app calls, the user sees an Android approval screen; an accepted grant lasts up to five minutes, and denial, timeout, expiry, or revoke fails closed and is recorded in the app database. This is an application-level prototype, not a system-wide zero-trust boundary or an immutable audit ledger.

### 5.2 Optional Local Context Bridge
The `TraceweaveProvider` ([`TraceweaveProvider.java`](agent_os/android/src/com/inceptless/traceweave/TraceweaveProvider.java)) is an optional local context adapter in the Android prototype:
- **Signature Protection**: Bound to `android:protectionLevel="signature"`. The bridge requires matching APK signing identity. Agent OS and the Edge app now share one signing identity, and the bridge has been enabled and exercised on the device. No HSM release-signing process is implemented.
- **Current validation**: The Pixel 6a tests cover (a) a bounded synthetic local-history summary and (b) one **real production read** through the scoped Binder service on 2026-10-31, authorised by the user for five minutes. That read returned structural fields only (counts such as `history_records = 3461`); no history rows, personal content, calendars or notifications were read or recorded, and the receipt notes that Edge reported a stale initial state so no prediction could be evaluated.
- **Privacy Boundary**: The provider returns data through a signature-protected Binder interface. The app declares `INTERNET` for optional cloud reasoning; global configuration alone does not authorize transmission. Each cloud planning request requires an exact payload preview and single-use user approval; subsequent execution observations remain local.

---

## 6. Practical Application Scenarios & Real-World Use Cases

This section describes product hypotheses and experimental components, not capabilities delivered by the current app prototype. The repository does not contain an AOSP/GrapheneOS fork, a deployed third-party daemon, cross-app autonomous control, continuous sensor monitoring, wearable integration, or unattended background device-to-device sync. A manual pairing-and-sync entry ships in the released app and was validated there, with the old protocol, on two isolated installs of one device; the new protocol has not run on a phone, and cross-device sync has not been verified. The sync runtime is included in every release and its packaging is checked by the release verifier. The Rust daemon is disabled pending authenticated IPC and encrypted persistence; performance and power figures below are not release guarantees.

### 6.1 Third-Party Agent & Standalone Bot Ecosystem Integration

External-agent interoperability is a future direction. Current validation covers the Android app's local task flow and narrowly scoped Binder capability examples; it does not establish support for the listed external agents or local daemon processes.

1. **Autonomous Ghost Operator (Cross-App Mobile Task Execution)**
   - *Problem*: Everyday consumer and enterprise applications (WeChat, Lark, Meituan, internal ERPs, mobile banking) lack open public APIs. Cloud agents remain trapped in conversational isolation unable to take mobile actions.
   - *Prototype status*: General third-party task submission and silent cross-application navigation are not implemented. The Agent-IR and accessibility-related code is experimental and has not passed end-to-end device acceptance for this scenario.

2. **Low-Power Continuous Telemetry & Proactive Physical Intervention**
   - *Problem*: Cloud-hosted agents cannot monitor physical user context without constant battery-draining GPS/microphone streaming, which triggers Android's Low Memory Killer (LMK) within minutes.
   - *Prototype status*: No always-on sensor fusion or proactive background daemon is delivered. Sensor collection in the Android prototype is off by default and user-controlled; the Rust daemon cannot start.

3. **Personal E2EE Memory Substrate & Zero-Trust Context Vault**
   - *Problem*: Users interact with multiple specialized agents (e.g., coding copilots, financial advisors, medical trackers) but cannot risk uploading sensitive personal records, financial history, and home addresses to disparate cloud providers.
   - *Prototype status*: The Android app encrypts its local task and memory payloads and exports a passphrase-protected archive. Vector-clock merge with tombstone priority and conflict candidates is implemented and device-tested; the manual sync entry ships in every release. Cross-device sync has not been verified, and the Rust file-backed store rejects persistent writes in release builds.

4. **Heterogeneous Dual-Brain Orchestration (Edge-Cloud Cost & Latency Optimization)**
   - *Problem*: Routing all conversational turns and routine device inquiries to cloud frontier models incurs high API token costs and introduces 1-3 second round-trip latencies.
   - *Prototype status*: Local rule-based planning, experimental SLM/TCE code, and optional cloud configuration exist in separate components. The claimed task share, latency, and cost reductions have not been established by reproducible production measurements.

5. **Wearable Hardware PTT & Microsecond Peripheral Wakeup**
   - *Problem*: Interacting with mobile AI requires high friction: pulling out the phone, unlocking the screen, launching an app, and clicking a microphone button (5-8 seconds).
   - *Prototype status*: Smart-ring, smart-glasses, and system-key integrations are not implemented or verified as Agent OS capabilities.

### 6.2 Experimental Components and Validation Scope

The repository contains the following experimental components. Their presence in source does not mean they are end-to-end device capabilities:

1. **Multi-Level Agent-IR Compilation & Deterministic Security Gates**
   - Inspired by MLIR multi-level intermediate representation, Traceweave lowers tasks through four formal compilation passes: `SemanticNormalizationPass`, `DataPrivacyRedactionPass` (PII masking across scopes), `CycleAndDeadlockDetectionPass` (Kahn topological sort preventing circular dependencies), and `ExecutionLoweringPass` (deterministic lowering to a sorted execution plan).

2. **Traceweave Compute Engine (TCE) Heterogeneous Scheduling**
   - Experimental scheduling and kernel code; GPU/Vulkan and Edge TPU execution, thermal policy, and the cited latency are not verified as an end-to-end device runtime.

3. **Disabled Background Daemon (`agentosd`)**
   - The binary, deployment command, and Magisk hooks now refuse to start or install the daemon. Re-enable only after authenticated IPC, per-action authorization, and encrypted persistence are implemented and reviewed.

4. **Experimental Voice DSP**
   - DSP and audio-related code exists, but continuous microphone ingestion, latency, and recognition quality are not part of the Phase 1 device acceptance.

5. **Encrypted Memory Archive and Experimental Sync Code**
   - The Android app supports user-created encrypted archive import/export. Memory merge uses vector clocks, tombstone priority and explicit conflict candidates (device-tested). The Rust sync transport carries those records over TLS 1.3 with X25519MLKEM768 (the earlier libp2p/Noise transport is gone); the new channel has been tested on a computer, not yet between two phones, and is not exposed through a running daemon.

6. **Scrollable Prototype Interface and Optional Overlay**
   - The main screen scrolls. The overlay service is optional and requires Android overlay access; the telemetry cards show prototype state and synthetic simulation values, not measured hardware performance.

---

## 6.3 Verification toolbox

| Script | What it proves | Typical use |
| :--- | :--- | :--- |
| `agent_os/tests/` (`unittest discover`) | Catalog, format arity, literal ratchet, runtime structure, release metadata | Every change |
| `agent_os/scripts/release_preflight_android.py` | Build, signature, packaged inputs, upgrade path, host tests, release notes | Before publishing |
| `agent_os/scripts/smoke_candidate_android.py` | The candidate APK installs, launches and shows its first screen | After the preflight |
| `agent_os/scripts/device_regression_android.py` | Action, workflow and document flows on a device (`--suite documents` for the document chain) | After UI or text changes |
| `agent_os/scripts/release_notes_android.py` | Version, signer, schema and runtime flags written from build provenance | Publishing |
| `agent_os/scripts/measure_power_android.py` | Battery slope while unplugged; refuses to run while charging | Power work |
| `agent_os/scripts/check_a11y_android.py` | Every clickable speech-class control on the current screen has a label | Accessibility work |

All device scripts take `--serial`; none of them start a replacement server or install anything outside the validation packages.

## 6.4 Current Verification Status

A short policy for which strings belong in the bilingual catalog is in [docs/i18n_policy_2026-10-31.md](docs/i18n_policy_2026-10-31.md).

A one-page capability and limits overview is in [docs/capability_overview_2026-10-31.md](docs/capability_overview_2026-10-31.md).

The six follow-up optimizations (documentation alignment, sync packaging, SAS pairing, model reliability, code/structure split, audit and dark mode) are summarized in [docs/optimization_round_2026-10-31.md](docs/optimization_round_2026-10-31.md).

The current three-layer verification result is summarised in [docs/stage_status_2026-10-31.md](docs/stage_status_2026-10-31.md).

The A–F boundary-closing milestones are tracked in [docs/agent_os_milestones_2026-10-30.md](docs/agent_os_milestones_2026-10-30.md): 28 of 30 are complete with dated device or host receipts. Three require external resources and are not claimed: independent audit, a second device matrix, and power-meter-grade energy measurement. Device results in this repository come from one Pixel 6a unless stated otherwise.

### Two tracks

- **Track A — 0.1.5 release candidate:** frozen. Only fixes for critical Proof 1 defects are
  accepted. Proof 1 (two physical Android devices) has not run, so the release gate is
  `BLOCKED_BY_HARDWARE`; it is not reported as passed.
- **Track B — Ported Personal Computing:** the Portable Substrate research line in
  [docs/portable_substrate_positioning_2026-11-13.md](docs/portable_substrate_positioning_2026-11-13.md).
  It targets PC-0 (portable Rust core), PC-1 (macOS/Linux reference node), PC-2 (personal
  identity and recovery) and PC-3 (task continuity), plus Proof H (Android ↔ macOS memory
  continuity). It must not change the frozen database, wire protocol or release state.

## 7. Hardware Deployment & Verification

The Phase 1 app prototype was exercised on a physical **Google Pixel 6a** running GrapheneOS / Android 17 (API 37). This validates selected app behavior only; it is not an AOSP image, full hardware validation, or a release readiness result. See the [dated acceptance record](docs/agent_os_phase1_acceptance.md).

The build example below uses a debuggable validation manifest that allows cleartext test traffic. It is for an isolated test package only and must not be distributed as a release APK.

### Prerequisites
- Android SDK Platform 35 (`platforms/android-35/android.jar`)
- Android Build-Tools 35.0.0
- Rust toolchain (`stable` or `nightly`) with target `aarch64-linux-android`
- Android NDK r27b or higher

### Compilation and Installation

```bash
# 1. Optional experimental Rust core build; the daemon cannot be deployed
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
cargo build --release --target aarch64-linux-android --manifest-path agent_os/core/Cargo.toml

# 2. Build and sign the isolated validation APK (not an OS image)
python3 - <<'PY'
import getpass
import os
import subprocess

env = os.environ.copy()
env["AGENT_OS_KEYSTORE_PASSWORD"] = getpass.getpass("Keystore password: ")
subprocess.run([
    "python3", "agent_os/scripts/build_android.py",
    "--android-jar", os.path.join(os.environ["ANDROID_HOME"], "platforms/android-35/android.jar"),
    "--build-tools", os.path.join(os.environ["ANDROID_HOME"], "build-tools/35.0.0"),
    "--keystore", "android/build/development.keystore",
    "--key-alias", "traceweave",
    "--manifest", "agent_os/tests/android/manifest-target.xml",
    "--extra-source", "agent_os/tests/android/DeviceValidationActivity.java",
    "--output-dir", "agent_os/build/phase1-validation",
], check=True, env=env)
PY

# 3. Install the isolated validation package on a test device
adb install -r agent_os/build/phase1-validation/agent-os.apk

# 4. Launch the validation app; its package is not com.inceptless.traceweave
adb shell am start -n com.inceptless.traceweave.validation.target/com.inceptless.traceweave.DeviceValidationActivity
```

---

## 8. Repository Organization

```
.
├── README.md               Master architectural specification and project documentation
├── LICENSE                 Licence text (AGPL-3.0-or-later); layers in LICENSING.md
├── agent_os/               Android device-adapter prototype and portable-core experiments
│   ├── android/            Android app services, activities, overlay, and providers
│   ├── core/               Rust native library; agentosd runtime is disabled
│   ├── sdk_python/         Experimental Python client SDK for local substrate IPC
│   └── scripts/            Compilation, packaging, signing, and device deployment pipelines
├── research/               Traceweave Research scientific subproject
│   ├── README.md           Mathematical foundations and research overview
│   ├── pyproject.toml      Research package configuration
│   └── traceweave/          Feature extraction, recurrence, forecasting, and probes
├── docs/                   System specifications, protocol definitions, and audit reports
│   ├── portable_substrate_positioning_2026-11-13.md   Portable Substrate plan and Proof H
│   ├── protocol/           Substrate protocol specification and agent manifest JSON schemas
│   └── archive/            Historical engineering design records and hardware migration notes
└── native/                 Cryptographic and numerical acceleration libraries
```

---

## 9. Community & Issue Reporting

We actively encourage community participation, issues, and security feedback:

- **Issue Tracker**: Submit bugs, enhancement proposals, and architecture questions through [GitHub Issues](https://github.com/haeliotang/traceweave/issues).
- **Bug Reports**: Please include the device model, OS build (for example, the tested Google Pixel 6a / GrapheneOS / Android 17 build), relevant `adb logcat` output (filtered by tags `AgentOsValidation`, `SubstrateService`, `AgentOS`, `HardwarePeripheral`, `agentosd`), and deterministic reproduction steps.
- **Security Disclosures**: Report vulnerabilities privately to support@inceptless.com; see [SECURITY.md](SECURITY.md). Do not include credentials or personal device data in public issues.

---

## 10. Contributing

Project governance, the code of conduct and how to cite this repository are documented in
[GOVERNANCE.md](GOVERNANCE.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) and
[CITATION.cff](CITATION.cff).

Contributions from systems engineers, machine learning researchers, and security practitioners are warmly welcomed. See [CONTRIBUTING.md](CONTRIBUTING.md) for scope, synthetic fixtures and reproducible checks. Traceweave follows a structured development workflow:

### Development Workflow
1. **Fork & Branch**: Fork the repository and create a feature branch (`git checkout -b feature/agent-ir-pass` or `fix/sensor-fusion-deadlock`).
2. **Coding Standards**:
   - **Rust Runtime (`agent_os/core`)**: Adhere to `clippy` and `cargo fmt`. Maintain zero compiler warnings. Always verify 16KB page alignment on aarch64 cross-builds (`-C link-arg=-Wl,-z,max-page-size=16384`).
   - **Android app (`agent_os/android`)**: Preserve lifecycle handling, visible user approval, and permission checks; describe behavior only when verified.
3. **Verification**:
   - All unit tests must pass cleanly (`cargo test --manifest-path agent_os/core/Cargo.toml`).
   - Hardware validation should be verified on physical Android silicon (or compatible AOSP arm64 emulator).
4. **Pull Request**: Open a pull request against the `main` branch with a clear description of the architectural motivation, test receipts, and hardware validation results.

---

## 11. Open Source License

Traceweave is licensed in layers: the application, runtime and services are
**AGPL-3.0-or-later**; the client SDKs, protocol schemas and conformance tests are
**Apache-2.0**; documentation is **CC-BY-4.0**.

See [LICENSING.md](LICENSING.md) for the path-to-licence table, the licence history
(earlier releases stay Apache-2.0) and the brand-asset terms. Third-party components keep
their own licences; see [NOTICE](NOTICE).

---

## 12. Governance & Authorship

Traceweave is initiated, engineered, and governed by **Inceptless**.

- Parent Entity: Inceptless
- Core Product: Traceweave
- Subsystems: Traceweave Substrate (portable core, in progress), Traceweave Android Adapter (prototype), Traceweave Protocol, Traceweave Research
- Copyright: (c) 2026 Inceptless. Code and documentation are licensed as described in [LICENSING.md](LICENSING.md); the project name, logo and icons are brand assets (`LicenseRef-Inceptless-Brand`) and are not covered by the source licences.
