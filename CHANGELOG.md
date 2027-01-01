# Changelog

Every release is also published with build reports and checksums on the
[releases page](https://github.com/haeliotang/traceweave/releases). This file records
what changed between versions; the prototype disclaimer from the README still applies.

## Unreleased

### Post-quantum migration

One library, `agent_os/crypto`, now does the cryptography of the node and both apps, apart from keys
in the Android Keystore and the Edge private computation. Suites and policy are in one place. The design is in `security/CRYPTO-ARCHITECTURE.md`. **Tested on computers only, not on a phone,
and not reviewed by an outside expert.**

What changed:

- Traffic between Traceweave devices uses TLS 1.3 with X25519MLKEM768 and nothing else. This
  replaces libp2p, Noise and Ed25519 in phone sync, and TRPT/1 and token-only HTTP in the node.
- Identity, device, handoff, approval and release signatures need ML-DSA-65 **and** ECDSA P-256.
  Recovery also needs SLH-DSA. Identity and device ids no longer depend on a key.
- Passphrase files use Argon2id (64 MiB) and AES-256-GCM: `.taos` archives (`TAOS4`), node backups
  and handoffs (`TWPH4`), and `.edgea` archives (`TFEDGE02`). Archives fetched from a phone are
  encrypted now.
- Pairing shows twelve digits; each person types the half that the other screen shows.
- Memory archives have data schema 7. They say how many damaged records were left out and why an audit
  trail is not complete.
- The app database is version 21: history is stored sealed and the audit chain has a keyed anchor.
- Release directories can carry a signed manifest. The release key does not exist yet, so there is
  no signed release.
- `agent_os/core` lost its unused cryptography, vault and peer code.

What you must do:

- **Pair phones again.** Old pairings do not work, and both phones need the new version. This also
  replaces the pairing and channel-binding entries under "Other changes" below.
- **Enter the cloud API key again** in the app settings.
- **Move old node files** with `traceweave-node migrate`. It brings content over, but no identity,
  devices or grants: make or join an identity, enrol the devices and authorise tasks again.
- **Sign owner approvals again.** Approvals made with ECDSA alone are refused.
- Confirm once when you import an older `.taos` archive, then export a new one. Older app versions
  cannot read new archives, and the database cannot go back.
- Older plain `.tar.gz` device archives stay unencrypted, and `TFEDGE01` archives need
  `--legacy-container` or `edge_encrypted_archive.py migrate`.

What stays classical:

- the Android signature of the APK, and TLS to cloud model services and GitHub;
- Groth16 proofs over BLS12-381 and the base oblivious transfer of the private computation;
- Ed25519 signatures inside imported `weave-record/1` files, which another project defines;
- anything recorded from older versions: a future quantum computer may read it, and nothing here
  can change that.

### `weave-record/1` is retired

- `weave-import` and `weave-verify --promote true` refuse containers of this format unless
  `--accept-retired-format true` is given: the embedded verifier can call a forged one `valid` (Hyphaweave S-01,
  S-19, S-20). Stored containers stay as they are and readable; every output marks them as retired.

### `weave-record/2` can be imported

- New node commands `weave2-import`, `weave2-verify` and `weave2-list`, with the Hyphaweave 2.0.0 verifier and a store
  of their own. Trust comes only from a `weave-policy/1` file given with each command. Identity recoveries and
  revocations seen once are used in every later check. Not in the Android app, and not tested on a phone.

### Other changes

- `native/zk_alignment`: arkworks 0.5 -> 0.6 (ark-crypto-primitives 0.6.1), clearing
  RUSTSEC-2026-0664 (Merkle multi-proofs, which this crate does not use) and RUSTSEC-2025-0055,
  and dropping the unmaintained paste. The circuit, the proof package format and the verifier
  command are unchanged: packages made with 0.5 and 0.6 verify under either version. Proving and
  verification now run on one thread, because the parallel mode of 0.6 makes the sixteen-node
  witness check stall. For the four-node circuit this halves peak memory (1987 to 970 MB) and
  slows setup (7 to 34 s) and proving (4 to 11 s); verification time is unchanged. The RustSec check in CI covers this crate too.
- Code-based (SAS) pairing: the listening device now keeps the connection open until its answer
  has been delivered. Before, it closed right after queuing the answer, and the dialing device
  failed with "peer closed the pairing session" instead of showing a code. The pairing nonce now
  comes from the system random source; it was a constant, so the same two devices always got the
  same six digits. The wire format is unchanged.
- Dependencies: the sync transport (`agent_os/sync`) and the four libp2p probes move snow
  0.10.0 -> 0.10.3 (RUSTSEC-2026-0626, handshake rollback), url 2.5.8 -> 2.5.9
  (RUSTSEC-2026-0592) and curve25519-dalek 5.0.0 -> 5.1.0, and drop curve25519-dalek 4.1.3
  (RUSTSEC-2026-0620). Yanked ecdsa 0.17.0, serde 1.0.229 and pin-project-lite 0.2.17 are
  replaced in the agent_os lockfiles that used them. CI now checks these lockfiles against the
  RustSec advisory database.
- Dependencies: serde_json 1.0.154 -> 1.0.157 in the four agent_os lockfiles (core, node, portable, weave_import), clearing RUSTSEC-2026-0649, -0650 and -0659. No other package changed.
- Sync payloads now carry a P-256 channel binding: every request and response includes the
  sender's Android Keystore public key, a fresh 32-byte nonce and a signature over both device
  fingerprints, the nonce and the payload digest. A copied sync seed alone can no longer sync.
- Pairings record the peer's P-256 fingerprint (schema 18). Pairings made before this, and
  pairings completed through the code-based (SAS) flow, show "no P-256 binding" and refuse to
  sync until they are re-paired by fingerprint.
- Rejected bindings are recorded in the audit trail as `sync_binding_rejected:<reason>`;
  successful background syncs no longer fall back to unbound payloads.
- A lost response during the **first** sync is recoverable too: while no challenge chain exists
  only the predefined all-zero challenge is accepted, and the bootstrap round records it as an
  accepted historical value, so a retry converges instead of failing forever.
- The binding is bound to a session, not just to a payload: it now carries a signed timestamp
  (two-minute window), a rolling challenge the peer must echo, and an acknowledgement of the
  request nonce (schema 19 persists the challenge state). A captured payload can no longer be
  replayed after a restart or after the in-memory nonce cache expires.
- Out-of-band pairing: the pairing dialog can copy a `TRACEWEAVE-PAIRING-CARD-2` card
  (fingerprint, sync id, optional LAN address, checksum) and paste it on the other device, so
  the peer identity travels through a channel you control instead of the network. The card's
  checksum now covers every field (including the address); it detects copy errors but is not
  authentication, so only a card the user carried personally is trustworthy.
- The manual pairing path no longer shows a display-only six-digit code. It asks you to confirm
  the full fingerprint and states plainly that the fingerprint is only trustworthy if you
  carried it yourself; code-based (SAS) pairing already binds both P-256 fingerprints and both
  transport keys. Code-based pairings now record the peer's P-256 fingerprint, so they can sync.
- The `weave-record/1` import crate (`agent_os/weave_import`) moved the embedded Hyphaweave
  H1 verifier to v1.0.1 (`7748caf40757b5ceec3d821cf0986b67e58e2e46`, was v1.0.0 `0a417e3`).
  v1.0.1 fixes reference kind claims: a claim on a reference resolved to `erased` is no longer
  checked, the claims on `actor.grant`, an erasure's `basis`, a grant's `evidence` and a
  consent's `data_subject` now are, a placeholder's `attestation` claim other than
  `weave.erasure` is a container error, and the Rust verifier rejects a kind name without a
  dot. Reports at that pin say `verifier.version` `"1.0.1"`. Stored containers keep their old
  reports; a container with one of those inputs can be judged differently when re-verified,
  and `weave-verify` says so (`reproduced:false`). Details in
  `docs/weave_record_import_2026-11-15.md` §2.
- The import crate now embeds H1 at v1.0.2 (`7353a1fa3a38a01b28ea92abecd0821ce3043679`, was
  v1.0.1 `7748caf`). v1.0.2 resolves a reference to a record that the context holds both as
  a `weave.erased` placeholder and live (in the keyset, or also in the container) to
  `erased`, not `found`. On such inputs 1.0.1 could stop without a report (a panic, which
  ended the importing process); 1.0.2 reports a verdict: claims on such a reference are not
  checked, label propagation and consent through it are reported unchecked and unresolved,
  and an `actor.grant` or a withdrawal that needs it as a valid target no longer finds one.
  The import decision still follows H1's verdict unchanged; Traceweave resolves no reference
  itself. Reports now say `verifier.version` `"1.0.2"`. Stored containers keep their old
  reports; a container with such an input can be judged differently when re-verified, and
  `weave-verify` says so (`reproduced:false`). Details in
  `docs/weave_record_import_2026-11-15.md` §2.

## 0.1.4 — 2026-11-07

这次发布主要是"把承诺变成真的"：审计、记忆、同步、权限几处原来只在文档里成立的东西，现在有代码与设备验证。

### 审计与防篡改

- 删除任务不再删除审计行，改为追加 `task_deleted` 事件；导入档案的任务墓碑同样追加事件。以前删一个任务就会让防篡改校验永久报错。
- 移除读取时自动重签名的 `ensureAnchors`：它会在校验时替被改写的历史行补签 MAC，等于把"设备密钥锚定"作废。锚点基线（条数+链头）改存到数据库之外、用设备密钥 MAC 保护。
- 旧库升级路径：审计页提供**一次性显式**「重建锚点」，并在页面上永久标注"基线曾重建过"；绝不自动重签。
- 审计摘要改用长度前缀（schema 14），消除 `|` 拼接的字段歧义；旧行保持 v1，既有链与锚点继续有效。
- 导出按链序（rowid）并携带逐行哈希；导入逐链校验并校验条数与声明的链头。修掉了"导出按 occurred_at 排序、头按 rowid 取"导致档案通不过自己校验的问题。
- 导入的审计事件带来源标记 `[导入]`（schema 15），不再伪装成本机证据；TSV 导出同样标注并防公式注入。

### 记忆与同步

- 编辑、删除、导入都写入 `memory_versions`：以前编辑的记忆不会同步，对端合并时会把旧内容写回来。
- 新增记忆历史（schema 16，每条最多 5 份）：详情页「历史版本（n）」可恢复，恢复前先记录当前内容。
- 同步种子改由不可导出的 Keystore 密钥包裹；旧的明文种子一次性迁移删除。密钥丢失时不会静默换新身份。
- 合并时钟加入单调下界（HLC-lite）：墙钟回拨不再产生"更旧的编辑"。
- 配对必须输入对端显示的 6 位码，常量时间比较；纯指纹派生码的局限已写入文档。

### 权限与可见性

- `SubstrateService` 现在要求用户授权的 `com.inceptless.traceweave.permission.BIND_SUBSTRATE`；任意应用不能再静默绑定。
- 注册的 Agent 记录到 `agent_links`（schema 17），连接时弹通知显示包名与签名前缀；设置里可逐条撤销（清会话与授权）；每 UID 最多 4 个会话。

### 平台行为

- 悬浮胶囊真正进入前台（常驻通知，`specialUse` 类型），不再在后台被冻结；隐藏时停止服务；主题切换不再让隐藏的胶囊重新出现。
- 主界面轮询改为一条 COUNT/MAX 查询判断变化，全量加载移到后台线程；筛选与搜索只重渲染内存列表。
- 屏幕适配 edge-to-edge，处理状态栏/挖孔/键盘 insets。
- 备份与设备迁移排除数据库与偏好（Keystore 密钥不迁移）；不可解密时主界面红字提示并提供显式重置入口；单条坏数据不再让整个列表消失。
- 修复打开记忆详情必然崩溃的 `StackOverflowError`（自 0.1.3 之前就存在）。

### 隐私

- 配对码/会话、无障碍读到的屏幕文本不再写入 logcat；诊断导出的崩溃原文经过清洗，说明文字改为"尽力而为"。
- 无障碍服务对密码字段置空文本；Java 与 Rust 两条脱敏路径规则对齐（补 password/token/secret/中文"密码"、AWS key、JWT）。

### 升级说明

- 数据格式 schema 13 → 17，**只能升级不能降级**：装回 0.1.3 会拒绝打开新库。回退前请先导出加密档案。
- 首次打开会一次性迁移锚点基线；如果审计页提示可以"重建锚点"，点一次即可（之后不会再自动重签）。

## 0.1.3 — 2026-11-04

- Floating capsule redesigned to the same design system as the app: card surface, 1 dp
  stroke, rounded corners, one filled primary action, 40 dp touch targets.
- The capsule follows light/dark theme changes live: the overlay rebuilds itself in
  `onConfigurationChanged` while keeping its expansion state and position.
- CI runs on every push and pull request again; the `[ci]` opt-in guard existed only to
  protect a private-repo Actions quota and is gone now that the repository is public.
- Host tests cover the audit wording (`AuditText`) and step wording (`StepText`) so a
  renamed state or a missing catalog key fails in CI instead of surfacing as raw
  identifiers in the UI.
- `CHANGELOG.md` added and linked from both READMEs.

## 0.1.2 — 2026-11-03

- Diagnostics export now carries `crash_history`: the last 20 crashes with timestamp,
  type and message.
- Diagnostics page gained a "Crash history (N)" list; entries stay on the device and can
  be cleared in one action.
- Dark mode: text fields inside dialogs follow the theme, so cloud configuration and
  passphrase prompts no longer switch to a white input surface.
- Settings shows the last background-sync result, and audit lines keep the reason
  (`skipped: no paired device`) instead of dropping everything after the colon.
- On-device model quality probe re-run at the catalog budget (256 tokens instead of the
  old 96): 26/50 both times, so the token ceiling was not the cause of the failures.

## 0.1.1 — 2026-11-01

- New launcher icon: the Traceweave mark (three traces converging into one thread),
  light adaptive-icon background, and the launcher colour resource renamed from
  `traceform_*` to `traceweave_*`.

## 0.1.0 — 2026-11-01

First public release.

- Local planning, task execution with per-step observations, and an audit trail.
- Encrypted memory vault, encrypted archive export/import, and compatibility with 0.6.x
  archives.
- Audit trail with a hash chain, device-key anchors, and the chain head carried inside
  exported archives.
- English and Chinese UI, single-colour design system, page-based navigation.
- Manual device pairing and sync entry points; two-device sync is still unverified.
