# Android APK 候选发布与恢复

本流程用于 Android APK 的本地候选验证与公开 Release 发布。

**当前状态（2026-11-07）**：仓库公开（`https://github.com/haeliotang/traceweave`），已发布 v0.1.0–v0.1.4 五个 Release，每个版本都是**开发密钥签名的侧载包**，不是生产签名、不是应用商店分发。

## 固定更新身份

当前包名是 `com.inceptless.traceweave`（2026-10-31 由 `org.traceform.agentos` 更名而来）。

**命名变更是一次应用身份变更**：新包是新 UID，旧安装无法覆盖升级，旧本地库也不会被新包读取。数据迁移只有一条受支持的路径：

1. 在旧版（0.6.x）里用「加密导出」生成 `.taos` 档案；
2. 安装新包；
3. 在新包里导入该档案。

## 发布纪律（每一条都由脚本强制，不靠记忆）

1. **工作区必须干净**：`build_report.json` 记录 `git_commit` 与 `git_dirty`；`package_release_android.py` 在 `git_dirty == true` 或缺少 commit 时拒绝打包。
2. **preflight 必须通过**：`release_preflight_android.py` 的 `preflight.json` 为 `ok: true` 才允许打包。
3. **正文不能留占位符**：`release_notes_android.py` 在 preflight 里总会写下「（未填写）」；打包时用 `--changes-from` 从 git 记录填入变更，填完仍有占位符就拒绝。
4. **tag 必须指向被构建的提交**：发布前 `git rev-parse HEAD` 与 tag 指向的提交必须相同；不要在发布后移动 tag，需要修改就升版本。
5. **CI 必须先绿**：`agent-os-android.yml` 的全部 job 在该提交上 success（定时任务只跑 `advisories`，不能代替）。
6. **正文与资产一致**：`verify_github_release.py` 现在会校验 tag 名、草稿状态、正文与 `RELEASE_NOTES.md` 完全一致，且不允许出现本地清单之外的多余资产（多一个 APK 就是失败）。
7. **已发布资产不可变**：需要改内容就发新版；只有正文（body）可以在不改变资产的前提下修正。
8. **每个 Release 必须带侧载标注**：正文与 `RELEASE_NOTES.md` 都包含「开发密钥侧载」段落与签名指纹。
9. **发布清单必须签名**：`package_release_android.py` 用 `--sign-key` 对 `RELEASE-MANIFEST.txt` 签名，`verify_github_release.py` 用仓库里固定的公钥 `security/release-key.pub` 验证。没有签名就报 `not_signed` 并失败，除非明确给出 `--allow-unsigned`（见下文）。
10. **正文提醒不可降级**：数据 schema 只前进；装回旧版会拒绝打开新库，回退必须先导出档案再卸载。

## 发布签名密钥（只做一次）

APK 签名由 Android 规定，仍是经典算法。发布清单另有一个签名：ML-DSA-65 与 ECDSA P-256 组合，两者都必须通过
（[CRYPTO-ARCHITECTURE](../security/CRYPTO-ARCHITECTURE.md) 第 9 节）。

**现状：密钥尚未创建，`security/release-key.pub` 不存在，所有已发布版本都没有清单签名。** 由维护者本人在受控电脑上执行：

```bash
# 1. 构建签名工具
(cd agent_os/crypto && rustup run 1.94.0 cargo build --release --locked --bin traceweave-release-sign)
export TRACEWEAVE_RELEASE_SIGN="$PWD/agent_os/crypto/target/release/traceweave-release-sign"

# 2. 生成密钥。口令在终端输入两次，至少 12 个字符；两个文件都不能事先存在
"$TRACEWEAVE_RELEASE_SIGN" keygen --key <仓库之外的离线介质>/traceweave-release.key --public security/release-key.pub
```

- `--key` 是用口令加密的私钥，只放在仓库之外的离线介质，另存一份副本；口令与它分开存放。
- `--public` 是固定公钥，要提交进仓库。必须在构建 APK 之前提交，否则工作区不干净。
- 命令会打印 `release key id`（96 位十六进制）。把它公布在仓库**之外**的渠道，例如项目网站，让用户能发现仓库里的公钥被换掉。
- 工具从不替换已有密钥。更换密钥是一次单独的、要写进 CHANGELOG 的决定。

## 标准发布步骤

```bash
# 1. 干净的提交 + 绿 CI
git status --short            # 必须为空
gh run list --limit 1         # conclusion=success

# 2. 构建同步库。脚本固定 Rust 1.94.0、NDK 26.3.11579264 和 Cargo.lock，并写出来源报告
python3 agent_os/scripts/build_sync_library_android.py \
  --ndk "$HOME/Library/Android/sdk/ndk/26.3.11579264" --output-dir agent_os/build/sync-runtime

# 3. 预检（编译、签名、组件剔除、原生库来源、网络策略）。完整命令见发布操作手册第 1 节
python3 agent_os/scripts/release_preflight_android.py ... \
  --sync-runtime agent_os/build/sync-runtime/libtraceweave_sync.so \
  --output-dir agent_os/build/preflight-<version>

# 4. 打包并签名。工具在终端询问发布密钥的口令；输出目录必须是新的
python3 agent_os/scripts/package_release_android.py \
  --preflight-dir agent_os/build/preflight-<version> \
  --output-dir agent_os/build/release-<version> --version <version> --changes-from <上一个 tag> \
  --sign-key <离线介质>/traceweave-release.key
# 输出必须是 "ok": true 且 "signature": {"status": "verified", ...}

# 5. 打 tag（指向被构建的提交）并创建 Release。签名后目录里的文件不能再改
git tag -a v<version> -m "Traceweave <version>" && git push origin v<version>
gh release create v<version> --title "Traceweave <version>" \
  --notes-file agent_os/build/release-<version>/RELEASE_NOTES.md \
  agent_os/build/release-<version>/*

# 6. 发布后自检：资产、tag、正文、清单签名
python3 agent_os/scripts/verify_github_release.py --tag v<version> \
  --release-dir agent_os/build/release-<version>
```

第 2 步见[同步库构建](sync_android_build.md)，第 3 步见[发布操作手册](release_runbook_2026-10-31.md)。
签名工具不在 `PATH` 时，用上文的 `TRACEWEAVE_RELEASE_SIGN` 或 `--release-sign-tool` 指定。

下载者可以单独验证。目录里必须正好是该 Release 的全部资产，提交是 tag 指向的完整哈希：

```bash
"$TRACEWEAVE_RELEASE_SIGN" verify --public security/release-key.pub \
  --dir <下载目录> --version <version> --commit "$(git rev-parse 'v<version>^{commit}')"
```

退出码：0 已验证，1 拒绝，2 用法错误，3 没有签名。只有 0 是成功；成功时还要把打印的 key id 与仓库之外公布的值比较。

## 什么时候可以用 `--allow-unsigned`

只有这三种情况：

1. 本地演练打包流程，产物不发布；
2. 复查 v0.1.4 及更早的版本，它们发布时还没有清单；
3. 发布密钥创建之前确实必须发布。此时正文要写明「本版本没有发布清单签名」。

结果仍会报告 `not_signed`，不能写成「已验证」。固定公钥提交之后，新版本不再使用这个选项。它也不会放行 `refused`：
签名错误、文件被改或密钥不符时，停止发布并查明原因。

## 恢复

如果发布后发现资产或正文有问题：

- **正文错误**：`gh release edit v<version> --notes-file <修正后的正文>`，资产不动；
- **资产错误**：不要覆盖上传，直接升版本重新走完整流程；
- **tag 指错提交**：删除该 Release 与 tag，修正后重新发布（这是唯一允许移动 tag 的场景，且必须记录在 CHANGELOG）。

## 签名与密钥保管

签名密钥、口令位置、恢复演练与季度检查见 [production_signing_decision.md](production_signing_decision.md) 与 [signing_custody_checklist.md](signing_custody_checklist.md)。离线备份档案位于仓库之外（`traceseave` 之外的个人目录），恢复演练必须定期执行并留收据。
