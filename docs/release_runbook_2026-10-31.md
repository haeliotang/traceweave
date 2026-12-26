# 发布操作手册（从提交到候选包）

本手册的命令最初于 2026-10-31 在设备与构建链上实跑过；失败处理来自真实踩坑。2026-12-27 按现在的脚本改写了第 0、1、1.5 与
3.5 节（同步库来源、发布清单签名、口令读取），**改写后的整条流程还没有用真实签名密钥跑过**。

## 0. 前置

| 项 | 值 |
|---|---|
| Android SDK | `~/Library/Android/sdk`（platforms/android-35、build-tools/35.0.0） |
| 签名密钥 | `agent_os/build/agent-os-rotation-20261025.p12`，别名 `agent-os-rotation-20261025`。2026-12 的审查在这个路径没有找到文件，先确认它的实际位置 |
| 口令 | 存在登录 Keychain，account 为 `agent-os-rotation-20261025`；service 名称**需要先核对**，见下文 |
| 期望签名指纹 | `9effee32f57b35c256529e97cd8db435813e84025d48601c00770b6adf95a6db` |
| 模型运行库 | `agent_os/build/model-runtime-production-probe/libtraceweave_local_model.so` |
| 同步运行库 | `agent_os/build/sync-runtime/libtraceweave_sync.so`，旁边必须有 `sync_library_build.json`；由 `build_sync_library_android.py` 生成 |
| 发布清单密钥 | 离线介质上的加密私钥；公钥固定在 `security/release-key.pub`（见[发布流程](agent_os_release_process.md)，尚未创建） |

### 先核对 Keychain 的 service 名称

两份文档写过不同的名称：本手册是 `com.inceptless.traceweave.agentos.signing`，`agent_os/README.md` 是
`com.inceptless.traceform.agentos.signing`。哪一个正确没有核对过。下面的命令只显示条目属性，不显示口令；能找到条目的那个才是对的：

```bash
security find-generic-password -s com.inceptless.traceweave.agentos.signing -a agent-os-rotation-20261025
security find-generic-password -s com.inceptless.traceform.agentos.signing -a agent-os-rotation-20261025
```

核对后设置变量，并把两份文档改成同一个名称：

```bash
SIGNING_SERVICE=<核对过的名称>
```

后面的命令都放在括号里并带 `set -eu`：查不到口令时立即停止，不会带着空口令继续构建。

## 1. 一条命令跑完检查

先构建同步库。直接用 cargo 编译的 `.so` 没有来源报告，preflight 会停在 `native_provenance`：

```bash
python3 agent_os/scripts/build_sync_library_android.py \
  --ndk "$HOME/Library/Android/sdk/ndk/26.3.11579264" --output-dir agent_os/build/sync-runtime
```

然后预检：

```bash
(
set -eu
PW="$(security find-generic-password -s "$SIGNING_SERVICE" -a agent-os-rotation-20261025 -w)"
test -n "$PW"
AGENT_OS_KEYSTORE_PASSWORD="$PW" python3 agent_os/scripts/release_preflight_android.py \
  --android-jar "$HOME/Library/Android/sdk/platforms/android-35/android.jar" \
  --build-tools "$HOME/Library/Android/sdk/build-tools/35.0.0" \
  --keystore agent_os/build/agent-os-rotation-20261025.p12 \
  --key-alias agent-os-rotation-20261025 \
  --expected-signer 9effee32f57b35c256529e97cd8db435813e84025d48601c00770b6adf95a6db \
  --model-runtime agent_os/build/model-runtime-production-probe/libtraceweave_local_model.so \
  --sync-runtime agent_os/build/sync-runtime/libtraceweave_sync.so \
  --previous-apk <上一版同签名 APK> \
  --output-dir agent_os/build/preflight-<version>
)
```

产物：`agent-os.apk`、`build_report.json`、`release_verification.json`、`release_notes.md`、`preflight.json`。

## 1.5 打包、签名、核对

```bash
python3 agent_os/scripts/package_release_android.py \
  --preflight-dir agent_os/build/preflight-<version> \
  --output-dir agent_os/build/release-<version> --version <version> --changes-from <上一个 tag> \
  --sign-key <离线介质>/traceweave-release.key
```

不给 `--sign-key` 时脚本以 `NOT SIGNED` 退出。`--allow-unsigned` 只在[发布流程](agent_os_release_process.md)列出的情况下可用。
发布与发布后的核对也在那份文档里。

## 2. 逐项含义

| 步骤 | 失败意味着什么 |
|---|---|
| native_provenance | 原生库旁边没有构建报告，或报告与当前源码、工具链不符；重新运行对应的构建脚本 |
| build | 代码或资源编译失败；看 stderr 尾部的 javac 错误 |
| verify | 签名/包内容/运行库/版本不符；**不要**用这个包发布 |
| host_tests | 逻辑回归；`AGENT_OS_BUILD_REPORT` 指向本次构建报告 |
| release_notes | 校验产物缺失，通常是 verify 先失败 |

## 3. 升级校验怎么准备“上一版”

当前构建链没有 `--version-code` 参数，直接复制清单改版本号：

```bash
python3 - <<'PY'
import pathlib
src = pathlib.Path('agent_os/android/AndroidManifest.xml').read_text()
prev = src.replace('android:versionCode="23"', 'android:versionCode="22"') \
          .replace('android:versionName="0.6.14"', 'android:versionName="0.6.13"')
pathlib.Path('agent_os/build/previous-manifest.xml').write_text(prev)
PY
# 再用同样的 build_android.py 命令 + --manifest agent_os/build/previous-manifest.xml 构建
```

把生成的旧包传给 `--previous-apk`，`release_verification.json` 里应出现 `previous_same_signer_upgrade_checked: true`。
反向验证：把当前版本当“上一版”传进去必须失败，否则说明检查失效。

## 3.5 改文案或界面后必须跑一次设备回归

```bash
(
set -eu
PW="$(security find-generic-password -s "$SIGNING_SERVICE" -a agent-os-rotation-20261025 -w)"
test -n "$PW"
AGENT_OS_KEYSTORE_PASSWORD="$PW" python3 agent_os/scripts/device_regression_android.py \
  --serial <serial> --android-jar ... --build-tools ... \
  --keystore agent_os/build/agent-os-rotation-20261025.p12 --key-alias agent-os-rotation-20261025 \
  --sync-runtime agent_os/build/sync-runtime/libtraceweave_sync.so
)
```

它会用 `manifest-documents.xml` 构建、安装、再跑 `RUN_SUITE` / `TASK_CENTER` / `RUN_DOCUMENTS`，结果写入 `device_regression.json`。

两个已知坑已固化在脚本里：

1. 用 `manifest-actions.xml` 构建会缺 `WorkflowValidationActivity`，案例直接报“活动不存在”；
2. `VERIFY_UI` 这类用例依赖前面的 `SEED_*` 用例，单独跑会 NPE，所以默认只跑自包含的三个代表案例。

关于哪些用例可以自动化、哪些必须人工点，见 [interactive_validation_cases](interactive_validation_cases_2026-10-31.md)。

参考结果：

- 快速套件 [device_regression_20261031](../artifacts/agent_os/next_stage/device_regression_20261031.json)（48 + 10 + 20 项）；
- 文稿套件 `--suite documents` [device_regression_documents_20261031](../artifacts/agent_os/next_stage/device_regression_documents_20261031.json)（20 + 8 + 6 项）。

`--suite documents` 按顺序跑 `RUN_DOCUMENTS → VERIFY_DOCUMENT_RESTART → WORKFLOW_GUARD_V4`：后两者依赖第一个用例创建的任务，顺序错了会 NPE。

## 4. 设备安装与冒烟

```bash
adb -s <serial> install -r agent_os/build/preflight-<date>/agent-os.apk
adb -s <serial> shell am start -n com.inceptless.traceweave/com.inceptless.traceweave.MainActivity
```

最小自动化冒烟：

```bash
python3 agent_os/scripts/smoke_candidate_android.py \
  --serial <serial> --apk agent_os/build/preflight-<date>/agent-os.apk \
  --output agent_os/build/smoke-candidate.json
```

它做三件事：安装候选包、启动 `MainActivity`、用 `uiautomator` 断言首屏元素（标题、状态徽章、功能磁贴）。注意断言只能放在**首屏可见**的元素上——导航栏在滚动区域下方，未滚动时不进辅助功能树（第一版就因此误判失败）。

人工冒烟清单（脚本覆盖不到）：任务、记忆、同步、审计各开一次；深浅色各看一遍；导出一次诊断。

## 5. 常见失败与处理（均在本项目真实出现）

| 现象 | 原因 | 处理 |
|---|---|---|
| `INSTALL_FAILED_VERSION_DOWNGRADE` | 设备上已装更高 versionCode 的包 | 先 `adb uninstall`，或提升 versionCode |
| `verify` 报 `Previous APK must be ... lower version` | 传了同版本或更高版本 | 用真正的上一版，或省略 `--previous-apk` |
| `Unexpected or unavailable production input: generated/gen/...` | 构建输出目录在仓库外 | 把 `--output-dir` 放在仓库内 |
| 测试因打包资源溯源失败 | `AGENT_OS_BUILD_REPORT` 指向旧报告 | 让 preflight 用本次报告，或手动设置环境变量 |
| 探针/验证包 versionCode 冲突 | 验证包 versionCode 更高，降级安装失败且**静默** | 先 uninstall 再 install，不要依赖 `-r` |

## 6. 回滚

1. 应用内数据：升级后 schema 只升不降，回滚前必须导出加密档案；
2. 包体：安装上一版 APK（需先卸载，会清数据）；
3. 发布材料：保留每次的 `build_report.json` 与 `release_verification.json`，二者是唯一可信来源。

## 7. 尚未完成

- 签名归属与分发渠道仍待决定（见 [distribution_readiness](distribution_readiness_2026-10-31.md)）；
- CI 恢复后可把本节第 1 条命令接进流水线。
