# 同步库的 Android 构建（可复现）

`agent_os/sync` 交叉编译成 `libtraceweave_sync.so`，由正式 APK 加载。它包含配对与同步通道，以及应用使用的加密入口（`NativeCrypto`）。
协议见 [CRYPTO-ARCHITECTURE](../security/CRYPTO-ARCHITECTURE.md) 第 6 节。

## 工具链

- Rust 1.94.0，带 `aarch64-linux-android` 目标。脚本通过 rustup 找到它，不使用 `PATH` 里的其他 cargo。
- NDK 26.3.11579264，API 29 的 clang。版本不同时脚本停止。
- 依赖由 `agent_os/sync/Cargo.lock` 锁定（`--locked`）。

```sh
rustup toolchain install 1.94.0 --profile minimal
rustup target add aarch64-linux-android --toolchain 1.94.0
```

## 命令

在仓库根目录运行：

```sh
python3 agent_os/scripts/build_sync_library_android.py \
  --ndk "$HOME/Library/Android/sdk/ndk/26.3.11579264" \
  --output-dir agent_os/build/sync-runtime
```

产物是同一目录下的两个文件，要一起保留：

- `libtraceweave_sync.so`；
- `sync_library_build.json`：源码、`Cargo.lock`、编译器和 NDK 的记录，以及库的 SHA-256。

`release_preflight_android.py`、`prepare_release_android.py` 和 `ci_android.py` 会核对这份报告。源码改动后必须重新构建。
**不要直接使用 `cargo build` 的输出**：旁边没有报告，发布脚本会拒绝。

编译中间文件默认放在 `agent_os/build/sync-target`，可用 `--target-dir` 或 `CARGO_TARGET_DIR` 改变；`--jobs` 限制并行数。

## 16 KB 页对齐（必须）

Android 15 起部分设备使用 16 KB 页；未对齐的 LOAD 段会触发系统警告并可能无法加载。`agent_os/sync/.cargo/config.toml` 固定了链接参数：

```toml
[target.aarch64-linux-android]
rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]
```

脚本用 NDK 的 `llvm-readelf` 检查每个 LOAD 段，对齐不是 16 KB 的倍数就失败。

## 已验证（旧传输层）

以下记录属于 libp2p/Noise 时期的库，不能证明现在的库在设备上可用：

- 2026-10-31：加入上述 rustflags 后重建，四个 LOAD 段 Align 均为 `0x4000`（修复前为 `0x1000`，隔离包启动时系统报“不符合 16 KB 对齐要求”）。
- 2026-10-31 在设备上复测：用对齐后的库重建隔离包并安装，启动时不再出现 16 KB 对齐警告。

## 注意

- 构建输出均被忽略，不进入仓库。
- 可复现指工具链、依赖和源码固定并有记录；没有做过两台机器逐字节比较。
