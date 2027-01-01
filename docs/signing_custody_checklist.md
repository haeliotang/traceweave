# 签名与口令保管清单

目标：**任何人只要拿着「档案 + 口令 + 本仓库」，就能在没有这台 Mac 的情况下恢复签名能力**。
本文件只写流程与位置，不写任何密钥或口令。

> **2026-12-27 更新**：现有档案是旧容器 `TFEDGE01`，密钥条目的 account 以 Edge 数据备份命名，用途没有分开。
> 读取时要加 `--legacy-container`。请按第 2.5 节迁移到新容器，并换用只给签名备份使用的新密钥。
> 迁移还没有做；完成前，本文件里的位置与命令描述的是旧档案。

## 1. 需要保管的三样东西

| # | 物件 | 现在的位置 | 谁持有 |
|---|---|---|---|
| 1 | 加密签名档案 `signing-backup-3ab8918d….edgea`（8.5 KB） | 本机 `local_device_archives/` 一份 + 本机之外一份 | 你 |
| 2 | **32 字节档案口令**（Keychain 项 `com.inceptless.traceform.edge.archive`） | 仅本机 Keychain | 你 |
| 3 | 恢复说明卡（由脚本生成，不含机密） | 与档案 #1 放在一起 | 你 |

只要 #1 与 #2 同时丢失，就**无法再为 0.1.x 发布更新**；只有 #1 丢失可以用 #2 重新导出，
只有 #2 丢失等于 #1 作废。所以两者必须**分开存放**。

## 2. 明确动作（一次性，约 10 分钟）

1. 生成恢复说明卡，直接写进备份目录：

   ```bash
   python3 scripts/signing_custody_card.py \
     --archive "<备份目录>/signing-backup-3ab8918d80e6401f8c35d5ebdcc95f92.edgea" \
     --keychain-account edge-backup-bf543cc620574a198c72bf87d6d9b44a \
     --passphrase-location "（手写填入口令存放位置，例如：家中保险箱内的密封信封）" \
     --output "<备份目录>/SIGNING-RECOVERY-CARD.md"
   ```

2. 在 Keychain 里把口令**读出来**（本机 GUI 操作，不经过聊天或截图）：

   ```bash
   security find-generic-password -s com.inceptless.traceform.edge.archive \
     -a edge-backup-bf543cc620574a198c72bf87d6d9b44a -w
   ```

3. 把结果写进**离线介质**：密封信封 / 密码管理器 / 离线 U 盘任一即可。要求：
   - 不与档案 #1 放在同一处；
   - 至少一份不是数字介质（防误删、防勒索软件）；
   - 记录**存放日期**与**知情人**，写进卡片的「验证日志」。

4. 在卡片上手写填好「Offline copy of the passphrase」那一行，**不要写成口令本身**，只写位置。

5. 把卡片与档案 #1 一起保存。

## 2.5 迁移到新容器（一次性）

新容器 `TFEDGE02` 在文件头写明用途 `signing-keys`。密钥由随机盐和用途派生，给传感器数据用的密钥打不开它。
迁移只读旧档案，不改动它。**由持有人本人在受控电脑上执行，密钥不经过聊天、截图或命令行参数。**

1. 生成新密钥（32 字节，64 位十六进制），直接抄到离线介质：

   ```bash
   python3 -c 'import secrets; print(secrets.token_hex(32))'
   ```

2. 存进登录 Keychain 的一个**新**条目。`-w` 放在最后且不带值，`security` 会提示输入：

   ```bash
   security add-generic-password -s com.inceptless.traceweave.signing.archive -a signing-backup -w
   ```

   这个密钥只用于签名备份：不用于 Edge 或设备数据档案，也不是 keystore 的口令或发布清单密钥的口令。

3. 迁移。脚本依次询问旧密钥和新密钥，写出新文件，重新读取并比较内容；两个密钥相同会被拒绝：

   ```bash
   python3 scripts/edge_encrypted_archive.py migrate \
     --input "<备份目录>/signing-backup-3ab8918d80e6401f8c35d5ebdcc95f92.edgea" \
     --output "<备份目录>/signing-backup-<日期>.edgea" \
     --purpose signing-keys
   ```

4. 用新档案跑一次第 3 节的演练：改用新的 `--archive`、`--keychain-service com.inceptless.traceweave.signing.archive`
   和 `--keychain-account signing-backup`，并**去掉** `--legacy-container`。
5. 演练通过后，用第 2 节第 1 步的命令为新档案重新生成说明卡（加上同样的 `--keychain-service`），
   并更新第 1 节的表格与离线介质。
6. 新档案和新密钥各有一份离开本机的副本、且演练通过之后，再处理旧档案的所有副本。旧密钥仍能打开旧档案，
   旧副本还在就等于没有分开。Edge 数据备份如果还在用旧密钥，不要删除那个 Keychain 条目。

存放位置：新档案一份在 `local_device_archives/`、一份在本机之外；新密钥一份在登录 Keychain、一份在离线介质。
离线的档案与离线的密钥不放在同一处。

## 3. 每季度验证一次（15 分钟）

旧容器需要 `--legacy-container`；迁移后去掉它，并加上 `--keychain-service`。选项给错时脚本会说明应该用哪一个。

```bash
python3 scripts/recover_signing_archive.py \
  --archive "<备份档案路径>" \
  --keychain-account edge-backup-bf543cc620574a198c72bf87d6d9b44a \
  --legacy-container \
  --unsigned-apk agent_os/build/agent-os-unsigned.apk \
  --expect "agent-os-rotation-20261025=9effee32f57b35c256529e97cd8db435813e84025d48601c00770b6adf95a6db" \
  --expect "traceform=e4bd7ecd43aba24b7759519e054b89d937417c1dbc08def02b7e9fd11584cf0c" \
  --output artifacts/agent_os/next_stage/signing_recovery_drill_<date>.json
```

看到 `"verified": true` 才算通过，把日期与结果记进卡片的验证日志。
2026-11-04 已通过一次：见 [signing_recovery_drill_20261104](../artifacts/agent_os/next_stage/signing_recovery_drill_20261104.json)。

## 4. 什么时候必须重做本清单

| 触发条件 | 要做的事 |
|---|---|
| 口令存放位置变更 | 更新卡片、重跑一次演练 |
| 换电脑 / 重装系统 | 先确认 Keychain 里的两条项仍在，再重跑演练 |
| 档案容器迁移（第 2.5 节） | 重新生成卡片、更新第 1 节、用新档案跑演练 |
| 密钥轮换或吊销 | 先读 [production_signing_decision](production_signing_decision.md)，再重新导出档案与卡片 |
| 对外分发渠道变更（商店） | 按决定文件的选项 C 重新评估，不要继续用开发密钥 |

## 5. 明确不做的事

- 不把口令写进仓库、聊天、日志或截图；
- 不在没有第 4 节触发条件时重新生成签名密钥；
- 不把「档案在备份盘上」当作「可以恢复」——只有演练通过才算。
