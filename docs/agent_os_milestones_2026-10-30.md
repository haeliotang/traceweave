# Agent OS 里程碑开发：未覆盖边界收口（A–F）

> **历史记录说明（2026-11-07）**：本文档是按日期追加的开发日志，保留当时的表述与判断，
> 包括当时的 CI 策略、候选包状态与"尚未公开"等字样。**当前状态不要从这里推断**：
> 版本与能力以 [README](../README.md)、[CHANGELOG](../CHANGELOG.md)、
> [设计决策登记](design_decisions_20261107.md) 与最新 [复审报告](audit_20261106.md) 为准。
> 例如 2026-10-31 的 `[ci]` 门控与"仓库私有"描述已在 2026-11-03 / 11-07 失效。


本文件把 2026-10-30 发布 0.6.13 后梳理出的未覆盖边界（A 发布验收、B 界面与系统集成、C 跨设备同步、D 端侧模型、E 安全与发布、F 功能范围）拆成可独立验收的里程碑，并规定执行顺序与完成判据。它是这条线的执行入口；每完成一项，在同一次提交里更新状态表并附证据。

相关文档：[后续开发记录](agent_os_next_stage_2026-10-27.md)、[发布流程](agent_os_release_process.md)、[记忆与工作流边界](agent_os_context_memory_workflows.md)。

## 0. 规则

1. 一个里程碑至少对应一次提交；状态只在收尾提交里改成"完成"，并附证据链接。
2. 证据优先：每个里程碑必须同时具备设备或宿主结果、`artifacts/` 下的 JSON 记录、文档段落三样；缺一项不算完成。
3. 合成数据是默认值。凡涉及真实数据（正式 Edge 历史、用户记忆、真实发送），必须先由用户当场授权，并记录范围、时间和清理方式。
4. 不降级判据。需要外部条件而暂时不满足的，标"受阻（外部条件）"，继续做下一项，不把"没测"写成"通过"。
5. 每个提交必须 CI 通过；真机结论必须写清机型、版本号、首次安装时间和是否重装。
6. 顺序可按依赖调整，但不得反向：C2 之前必须有 C1，F4 之前必须有 C 系列。

## 1. 基线（2026-10-30 22:30，0.6.13）

- 正式包 `org.traceweave.agentos` 0.6.13（versionCode 22），首装 2026-10-25 10:43:26，未重装；签名 `9effee32…`（开发密钥，非生产身份）。
- 自动验收：25 项宿主检查 + 43 项隔离真机用例 + 跨安装合成档案/分享工作流恢复；收据 [automation_0613](../artifacts/agent_os/automation_0613/acceptance.json)。
- 已有能力：手动加密档案导入导出、逐条冲突与删除审核、端侧模型导入与待审核文稿、SAS 配对与手动同步入口、GBNF 约束解码、只读审计日志、深色模式与双语目录、Traceweave/Edge 受限摘要（隔离验证）。
- 明确没有：跨两台真机的同步验证、真正的自动后台同步、系统级审计、生产分发渠道、独立审计、功率计级功耗。

## 2. 里程碑总览

| ID | 里程碑 | 依赖 | 条件 | 状态 |
|---|---|---|---|---|
| A1 | 旧版档案迁移复跑并记录 | — | 本机 | 完成（2026-10-30） |
| A2 | 真机功耗与热测量（受控） | — | 用户配合 | 完成（2026-10-31，单次点测） |
| A3 | 通知权限与通知发布 UI 验收 | — | 用户点按 | 完成（2026-10-30） |
| A4 | 整机重启与断电恢复验收 | — | 用户在场 | 完成（2026-10-30，仅整机重启） |
| A5 | 系统选择器入口覆盖矩阵 | — | 混合 | 完成（2026-10-30） |
| A6 | 档案导出保存 UI 验收 | A5 | 用户点按 | 完成（2026-10-30） |
| A7 | 通知权限申请接入正式应用 | A3 | 本机 + 点按 | 完成（2026-10-30） |
| B1 | 过期删除审核的 UI 路径 | — | 用户点按 | 完成（2026-10-30） |
| B2 | 多数量删除确认页 | — | 用户点按 | 完成（2026-10-30） |
| B3 | 真实分享发送与接收核对 | — | 用户点按 | 完成（2026-10-31） |
| B4 | 正式 Edge 历史读取与摘要质量 | A3 | 用户授权真实数据 | 完成（2026-10-31） |
| B5 | Traceweave 正式任务页授权/撤销 | — | 用户点按 | 完成（2026-10-31） |
| C1 | 同步协议设计（配对/撤销/回执/恢复） | — | 用户评审 | 完成（2026-10-30，用户批准） |
| C2 | 传输层接入正式代码（Noise/libp2p） | C1 | 本机 | 完成（2026-10-30） |
| C3 | 配对 UI 与双身份 | C2 | 第二台设备或同机双安装 | 完成（2026-10-31，对端指纹为合成） |
| C4 | 撤销、轮换与旧设备重入 | C3 | 同上 | 完成（2026-10-31） |
| C5 | 因果合并接入规范记忆库 | C1 | 本机 | 完成（2026-10-30） |
| C6 | 端到端同步（断网、冲突、删除、恢复） | C3、C5 | 同上 | 完成（2026-10-31） |
| D1 | 受控热与续航测量 | A2 | 用户配合 | 完成（2026-10-31，单次点测） |
| D2 | 更大样本质量评测（≥50 条固定提示） | — | 本机 | 完成（2026-10-31；JSON 判据后由 D2b 补充） |
| D3 | 长上下文、多轮、并发与取消压力 | D2 | 本机 | 完成（2026-10-31） |
| D2b | GBNF 约束解码与同模型配对测量 | D2 | 本机 | 完成（2026-10-31；10/10 vs 1/10，判据为键存在性） |
| D4 | 正式应用内生成与保存全流程 | D2 | 用户点按 | 完成（2026-10-31） |
| E1 | 生产签名身份与托管决策 | — | 用户决策 | 完成（2026-10-31，选 A） |
| E2 | 签名材料恢复演练（用恢复副本签测试 APK） | — | 本机 | 完成（2026-10-30） |
| E3 | 威胁模型与独立审计准备 | C1、E1 | 外部审计方 | 进行中（威胁模型完成，待审计方） |
| E4 | 发布检查单与回滚演练 | E2 | 本机 | 完成（2026-10-30） |
| F1 | 条件/分支步骤（模板 v4） | — | 本机 | 完成（2026-10-31） |
| F2 | 端侧规划器评测框架 | D2 | 本机 | 完成（2026-10-31，规则基线） |
| F3 | 多机型/多系统版本矩阵 | — | 其他设备 | 待开始 |
| F4 | 自动同步开关（默认关闭） | C6 | — | 完成（2026-10-31，隔离安装验证） |

## 2.0 与终极目标的差距

见 [milestone_gap_2026-10-31.md](milestone_gap_2026-10-31.md)：按“数据主权 / 设备无关 / 本地智能 / 系统级落地”四层列出 12 项缺口与优先级，其中跨两台真机同步与模型 token 上限是最靠前的两项。

## 2.1 状态盘点（2026-10-31）

- 共 30 项：**28 项完成**，1 项进行中（E3，缺外部审计方），1 项待开始（F3，缺第二台设备）。
- 所有里程碑的证据链接均已核对可解析（54 条链接）；A2/D1 的电荷计数值、B3 的接收字节数、B4 的结构化摘要字段、F4 的手动/自动同步结果均与文档一致。
- 基线一节里的“明确没有”是 0.6.13 当时的状态；其中“自动同步与配对”已由 C3/C6/F4 补齐（同步入口目前只存在于隔离安装，正式 APK 未打包同步库）。

### 外部依赖与解锁清单

| 项 | 需要什么 | 具备后怎么做 | 现在的替代结论 |
|---|---|---|---|
| E3 独立审计 | 一个外部审计方 | 交付[威胁模型](security_threat_model.md)、[同步设计](sync_protocol_design.md)、代码快照与构建说明；按范围 A→B→C 出报告 | 仅自评：威胁模型与审计范围已写，未审计 |
| F3 多机型矩阵 | 第二台 Android 设备（建议不同厂商/系统版本） | 安装隔离包跑核心用例、安装升级与档案恢复，记录差异 | 单机型（Pixel 6a，Android 15） |
| A2/D1 功率计级 | 外接 USB 功率计 + 恒温环境 | 按[测量协议](power_measurement_protocol.md)重复多轮 | 单次点测：基线 240 mAh/h、负载 588 mAh/h、+2.6 °C |
| CI 补跑 | GitHub Actions runner 恢复 | 从 `3c9d942` 起逐提交重跑，补上红叉记录 | 本地证据：26+ 宿主测试、Rust 单测、真机用例 |

任何一项条件具备时，按上表执行即可，不需要改动代码。

## 3. 里程碑详情

### A1 旧版档案迁移复跑并记录

**目标**：用 0.5.3 时期的隔离源包向当前代码构建的隔离目标包迁移合成档案，覆盖模板、任务、回执、墓碑、冲突选择、云端配置不继承、文件授权不迁移。

**步骤**：固定源包 `agent_os/build/acceptance-0.5.3/source/agent-os.apk`；用当前源码构建目标包（或复用与当前源码摘要一致的 0.6.13 验证包）；运行 `validate_legacy_migration_android.py`；核对两个 UID 不同、旧包不能读 schema 6、导入后新运行不继承授权。

**证据**：`artifacts/agent_os/next_stage/legacy_migration_rerun_20261030.json` + 文档段落 + 两个 APK 的摘要。

**完成判据**：脚本一次跑通；导出/导入收据都通过；记录明确写出未覆盖项（真实数据、断电）。

**结果（2026-10-30）**：源包 `acceptance-0.5.3/source`（`369c64ac…`）→ 目标包 `acceptance-0.6.13/target`（`69cf240e…`），两个 UID 不同、签名相同；`EXPORT_MIGRATION` 12 项、`IMPORT_MIGRATION_WITH_CLOUD_FIXTURE` 20 项通过，目标云配置未被覆盖；收据 [legacy_migration_rerun_20261030](../artifacts/agent_os/next_stage/legacy_migration_rerun_20261030.json)。脚本新增可选 `--output`，结果可直接入库。

### A2 真机功耗与热测量（受控）

**目标**：在拔电、静置冷却、固定亮度与勿扰条件下，用固定合成负载测一段时间的电量消耗、温度与调度状态；明确这是系统统计，不是外接功率计。

**步骤**：记录起始电量/温度/热状态；运行固定合成任务 30–60 分钟；采 `batterystats`、`dumpsys thermalservice`、`dumpsys deviceidle`；结束后再取一次；对比空载基线。

**证据**：`artifacts/agent_os/next_stage/power_trial_2026xxxx.json`，含方法、限界、原始采样摘要（不入库原始大文件）。

**完成判据**：有方法、有对照、有限界说明；若需功率计级结论，标"受阻（外部计量设备）"。

**结果（2026-10-31）**：拔线后用 Wi-Fi ADB 控制，屏幕常亮、亮度 80，先测 5 分钟静置基线，再测 10 分钟模型负载。电荷计读数：基线 20 mAh（约 240 mAh/h），负载 98 mAh（约 588 mAh/h）；电池温度 26.3 → 28.9 °C（+2.6 °C），热状态全程 0；起始与结束电量均为 100%，因此百分比无效，只有电荷计可用。见 [power_trial_20261031](../artifacts/agent_os/next_stage/power_trial_20261031.json)。**限制**：单次点测、无控温、未强制勿扰、系统电荷计而非外接功率计；负载窗口包含模型跑完后的空闲尾部。功率计级结论仍"受阻（外部计量设备）"。

### A3 通知权限与通知发布 UI 验收

**目标**：隔离包中真实触发 `POST_NOTIFICATIONS` 系统弹窗，分别走允许与拒绝；验证通知实际出现在通知栏、拒绝后任务降级不崩溃。

**证据**：`artifacts/agent_os/next_stage/notification_ui_2026xxxx.json`。

**完成判据**：两条路径都有记录；通知渠道状态与最终通知可见性有截图或 dumpsys 佐证。

**结果（2026-10-30）**：允许路径下通知渠道可用、通知被系统接受并出现在活动通知列表；拒绝路径下能力报告不可用、发布被拒绝、任务库仍可读。记录见 [notification_permission_ui_20261030](../artifacts/agent_os/next_stage/notification_permission_ui_20261030.json)。**发现的缺陷**：正式应用没有任何代码路径申请 `POST_NOTIFICATIONS`，Android 13+ 上通知能力默认不可用；已登记为 A7。

### A4 整机重启与断电恢复验收

**目标**：整机重启（以及一次 `adb reboot` 前的强制停止）后，验证未完成任务处于"结果未知"、不自动重放、档案可读、授权不继承、端侧模型状态可恢复。

**证据**：重启前后对照记录 + 文档段落。

**完成判据**：全部检查通过；若有失败，记录为缺陷并修复后重跑。

**结果（2026-10-30）**：`adb reboot` 后设备正常启动；重启前处于 `outcome_unknown` 的合成文稿任务仍是未知结果、验证字段为空，测试文件提供器的写入计数未变（无自动重放），重启前写入的加密档案可解密读取，重启前授予的能力在重启后调用被拒。见 [reboot_recovery_20261030](../artifacts/agent_os/next_stage/reboot_recovery_20261030.json)。断电与文件系统损坏未覆盖。

### A5 系统选择器入口覆盖矩阵

**目标**：建立"入口 × 状态（最近验收轮次/未测）"矩阵，覆盖：档案导入、档案导出保存、端侧模型导入、工作流文件选择、分享预览与系统分享。

**证据**：`docs/` 矩阵表 + 缺失项的补测记录。

**完成判据**：矩阵中每一项都有日期与记录链接，或明确标"未测 + 计划"。

**结果（2026-10-30）**：矩阵见 [system_ui_matrix.md](system_ui_matrix.md)。建立时 13 个入口中 5 个已验收、3 个部分验收、5 个未测；未测项分别归到 A3（通知权限）、A6（档案导出保存）、B1（过期拒绝 UI）、B2（多数量确认）、B3（实际发送）。随后 A3、A6、B2 完成，最新状态以矩阵为准。

### A6 档案导出保存 UI 验收

**目标**：在隔离应用走系统保存位置导出加密档案，设口令、读回解密并核对内容摘要；覆盖取消保存与错误口令。

**证据**：界面记录 + 读回核对。

**完成判据**：一次成功导出并读回；取消与错误口令路径至少各一次。

**结果（2026-10-30）**：系统保存位置导出 `agent-os-memory-20261030.taos`（775 B），读回后解密并核对到合成记忆与任务；两次口令不一致时提示“两次输入的口令不一致”且不打开保存位置；保存位置取消后显示“导出已取消”，下载目录没有新增文件。记录见 [archive_export_ui_20261030](../artifacts/agent_os/next_stage/archive_export_ui_20261030.json)。

### A7 通知权限申请接入正式应用

**目标**：让正式应用在用户首次使用通知能力时申请 `POST_NOTIFICATIONS`，拒绝后给出可操作提示且不破坏任务执行；补测开始前在系统设置中授权的路径。

**证据**：正式应用界面记录 + 权限状态前后对照。

**完成判据**：首次使用时出现系统弹窗；允许后通知可发布；拒绝后任务不崩溃并可重试。

**结果（2026-10-30）**：0.6.14 首次启动即弹出通知权限；拒绝后重启不再重复弹窗，设置页显示“Notifications: not enabled”和“Enable notifications”，重试后允许，权限变为已授予且设置页显示“Notifications: enabled”。隔离包中拒绝会提示“通知权限被拒绝；需在系统设置中开启后通知能力才可用”且应用保持运行。正式包拒绝当次进程结束并回到桌面，重启正常且无崩溃记录，已在记录中写明。见 [notification_permission_production_20261030](../artifacts/agent_os/next_stage/notification_permission_production_20261030.json)。

### B1 过期删除审核的 UI 路径

**目标**：用户在确认页停留期间修改本机待删记录，再点导入，应被拒绝并提示重新审核；数据不变。

**证据**：界面记录（文案、结果、数据核对）。

**完成判据**：拒绝路径与重新审核后成功路径都走通一次。

**结果（2026-10-30）**：在确认页停留期间由测试代码改动本机记忆，点导入被拒绝并提示“Records affected by archive deletions changed; review again”，记录未变；重新审核后确认页再次显示 1 条记忆和 1 个任务，导入成功且目标被删除。记录见 [archive_delete_stale_ui_20261030](../artifacts/agent_os/next_stage/archive_delete_stale_ui_20261030.json)。

### B2 多数量删除确认页

**目标**：3 条记忆 + 3 个任务的夹具，确认页显示 3/3，确认后精确删除这 6 个目标，其余记录不变。

**证据**：界面记录 + 数据核对。

**完成判据**：数量、目标、非目标保留三项都对。

**结果（2026-10-30）**：确认页显示“删除 3 条本机记忆和 3 个本机任务”，确认后六个目标全部删除、无其他记录被删，记录见 [archive_delete_multi_ui_20261030](../artifacts/agent_os/next_stage/archive_delete_multi_ui_20261030.json)。

### B3 真实分享发送与接收核对

**目标**：把合成文稿经系统分享选择器发给指定接收应用（如文件管理器/笔记），核对接收方实际收到内容与摘要一致；失败/未知结果不自动重发。

**证据**：发送记录 + 接收侧核对结果。

**完成判据**：至少一次成功接收；记录写清接收应用与合成内容。

**结果（2026-10-31）**：隔离包内创建分享工作流 → 运行 → 系统保存位置写入草稿并读回核验 → 创建分享草稿 → 授权打开系统分享 → 展开分享面板选择测试接收器 `Agent OS Share Receiver`。接收器写回 274 字节文本，首行 `# Sharecampingsummary`，与草稿一致；Agent OS 侧显示“已交给外部应用，但无法验证是否保存或发送”，并声明不会自动重放。见 [share_send_20261031](../artifacts/agent_os/next_stage/share_send_20261031.json)。**限制**：接收器是专门构建的测试应用而非第三方消费者应用；只在本机分享，没有真实消息或云目标。

### B4 正式 Edge 历史读取与摘要质量

**目标**：在用户逐任务授权下，经受限接口读取正式 Edge 摘要，评估字段完整性与可用性；不保存原始历史。

**证据**：`artifacts/agent_os/next_stage/scoped_edge_production_read_*.json`，只含结构统计与结论，不含个人内容。

**完成判据**：一次真实读取成功；摘要质量结论有明确边界（样本量、时间）。

**结果（2026-10-31）**：用户在授权弹窗选择 ALLOW FOR 5 MINUTES 后，正式应用经受限 Binder 服务读到真实摘要：`history_records=3461`、`eligible_pairs=2388`，但 `available=false`、`reason=stale_initial_state`、`horizon_steps=0`、`rollouts=0`、`eligible_for_intervention=false`，证据范围标注为未验证的本地历史模拟。**质量结论**：读取路径与结构校验成立，但 Edge 当时没有新鲜状态，因此没有可评估的预测——预测质量仍未验证。只记录结构化字段，未保存任何个人内容。见 [scoped_edge_production_read_20261031](../artifacts/agent_os/next_stage/scoped_edge_production_read_20261031.json)。

### B5 Traceweave 正式任务页授权/撤销

**目标**：在正式应用任务页完成"启用 Provider → 发起任务 → 授权 → 查看摘要 → 撤销 → 再次读取被拒"的完整交互。

**证据**：界面记录 + 撤销后拒绝的日志。

**完成判据**：全链路一次走通，撤销立即生效。

**结果（2026-10-31）**：正式应用设置页启用 Provider（“Enabled; each read requires per-task auth”），任务卡授权（“grant remaining ~5 min”），读取成功显示摘要，撤销后状态回到“Not granted”，再次读取弹出“该任务没有针对此 Agent 的有效能力授权”。测试后已把 Provider 恢复为禁用。见 [traceweave_task_ui_20261031](../artifacts/agent_os/next_stage/traceweave_task_ui_20261031.json)。**限制**：授权通过任务卡的预授权按钮完成，不是步骤启动弹窗；拒绝只以界面提示记录。

### C1 同步协议设计

**目标**：写清配对（双设备核对码）、身份绑定（Keystore + 传输 PeerId）、撤销、密钥恢复、回执、冲突合并、墓碑清理与威胁模型。

**证据**：`docs/sync_protocol_design.md` + 用户评审意见。

**完成判据**：设计覆盖上述七项且每项有失败路径；用户确认可以进入实现。

**结果（2026-10-30）**：操作人批准草稿作为 C2–C6 的实现依据。设计见 [sync_protocol_design.md](sync_protocol_design.md)；5 个待决策问题在 C2 开始前仍按“先做默认关闭、局域网优先”推进，后续再定。

**进展（2026-10-30）**：草稿完成，覆盖身份、配对、会话绑定、数据模型、冲突与删除、回执幂等、授权边界、恢复撤销、失败模式与 C2–C6 验收判据，并列出 5 个待用户决策的问题。等待评审。

### C2 传输层接入正式代码

**目标**：把 Noise/libp2p 从实验目录搬进正式传输模块，支持帧大小限制、超时、连接关闭语义；不改变默认关闭状态。

**完成判据**：宿主测试 + 两台本地进程互通；正式应用仍无自动同步入口。

**结果（2026-10-30）**：新增 [agent_os/sync](../agent_os/sync) crate（libp2p 0.57.1 + Noise + yamux），含帧上限 1 MiB、会话 8 MiB / 10,000 帧预算、域分隔且长度前缀的绑定转录、允许列表与 Ed25519 宿主验签器。10 项宿主单测通过；两个本地进程经 127.0.0.1 完成绑定与回显（server PASS frames=1、client PASS frames=3），未配对身份的连接被拒绝。crate 未接入 Android 应用，界面无同步入口。见 [sync_transport_c2_20261030](../artifacts/agent_os/next_stage/sync_transport_c2_20261030.json)。Android Keystore 验签与配对 UI 属于 C3。

**已修复缺陷（2026-10-31）**：隔离包启动时 Android 报“不符合 16 KB 对齐要求”，`libtraceweave_sync.so` 的 LOAD 段原为 4 KB 对齐。已在 `agent_os/sync/.cargo/config.toml` 加 `-Wl,-z,max-page-size=16384`，重建后四个 LOAD 段 Align 均为 `0x4000`；构建方式见 [sync_android_build.md](sync_android_build.md)。设备上的系统警告待下次安装时复测。

### C3 配对 UI 与双身份

**目标**：两台设备（或同机两 UID 退化验证）互相核对指纹并建立信任；拒绝未知设备。

**完成判据**：配对成功、错误码拒绝、重启后保持。

**结果（2026-10-31）**：配对记录表（schema 8）、6 位确认码、设置页配对对话框与错误路径全部落地。隔离真机验证：确认码固定 6 位且对同一输入确定、不同对端会变化；配对记录写入后跨进程重启仍在；确认码不一致和自配对均被拒且不产生记录；设置页输入对端指纹、生成确认码（实测 `039158`）、确认配对后记录可读。见 [sync_pairing_20261031](../artifacts/agent_os/next_stage/sync_pairing_20261031.json)。对端指纹目前是合成的，两套真实安装之间的传输级配对属于 C6。

**进展（2026-10-31）**：sync crate 交叉编译为 Android arm64（NDK 26.3、`aarch64-linux-android29`），JNI 探针在 Pixel 隔离包中跑通：两个本地端点完成绑定与回显，Keystore P-256 对 Rust 生成的绑定转录签名可在原生侧验签，篡改转录与不同 PeerId 均被拒。见 [sync_native_probe_20261031](../artifacts/agent_os/next_stage/sync_native_probe_20261031.json)。配对 UI、确认码、持久化与重启保持仍未实现。

### C4 撤销、轮换与旧设备重入

**完成判据**：撤销后立即断开；旧设备重入被拒；密钥轮换后旧回执失效。

**进展（2026-10-31）**：撤销（状态置 revoked、保留记录）、活动允许列表、轮换后仅新设备生效、旧设备与其指纹不能复用、未知设备撤销被拒，均已通过隔离真机验证；设置页“管理设备”列表可选中设备并撤销，撤销后活动列表为空。见 [sync_revocation_20261031](../artifacts/agent_os/next_stage/sync_revocation_20261031.json)。**结果（2026-10-31）**：交换处理器在每个请求前用 `SyncPairing.isActive` 复核对端；撤销后下一次请求直接返回 `{"error":"revoked"}` 并结束会话，客户端断言收到拒绝且本机数据未被改动（端到端脚本第 23 项用例）。**限制**：空闲连接不会在撤销瞬间被主动切断，而是下一次交互时终止；协议回执尚未实现，"轮换后旧回执失效"仍无对象可验。

### C5 因果合并接入规范记忆库

**目标**：把纯函数合并接入 `AgentStore` 事务，含被审核候选集合的不可变校验。

**完成判据**：并发编辑、删除优先、重放、上限 32 台四类测试通过。

**结果（2026-10-30）**：数据库升到 schema 7，新增 `memory_versions` 表；`mergeMemoryVersions` 在事务内合并并持久化，单一墓碑会删除记忆行并写入删除标记；`resolveMemoryVersion` 在事务内重读并核对被审核候选集合，变化即拒绝，选定内容应用后把各候选时钟合并并给本机加一。隔离真机 5 个用例通过：因果旧版本剔除、并发候选保留且不覆盖内容、墓碑删除与标记、重放去重、33 台拒绝、候选集合变化拒绝、解决后内容与时钟正确。见 [memory_merge_device_20261030](../artifacts/agent_os/next_stage/memory_merge_device_20261030.json)。合并尚未由同步传输驱动，候选选择 UI 不在本里程碑内。

**进展（2026-10-30）**：[MemoryMerge.java](../agent_os/android/src/com/inceptless/traceweave/MemoryMerge.java) 完成合并规则（向量时钟、并发保留、墓碑优先、32 台与同钟不同内容拒绝、解决后时钟合并）并通过 7 项宿主断言（`agent_os/tests/test_memory_merge.py`）。尚未接入 AgentStore 表与事务，也未做设备验收。

### C6 端到端同步

**目标**：两台设备（或两 UID）经加密传输完成一次真实同步：断网重试、冲突选择、删除传播、恢复。

**完成判据**：可重复脚本 + 收据；失败路径有记录。

**结果（2026-10-31）**：schema 9 增加 `memory_candidates` 持久化候选内容，导出携带全部版本，解决冲突时直接使用候选密文解出的内容。可重复脚本 [validate_sync_e2e.py](../agent_os/scripts/validate_sync_e2e.py) 在两套隔离安装上跑通 38 个用例，覆盖恢复（导出→重建）、断网失败后重试成功、首次收敛、并发编辑形成双候选、用户选择后单版本收敛、删除传播且不复活。收据见 [sync_e2e_scenario_20261031](../artifacts/agent_os/next_stage/sync_e2e_scenario_20261031.json)。**未覆盖**：节点身份用固定合成种子而非配对记录；仅回环；空闲会话在撤销后不会主动断开；没有协议回执与 manifest 差异。

**发现（2026-10-31，冲突）**：两套安装各自编辑同一条记忆后再交换，B 保留了两个候选，但 A 只看到一个——`exportSyncRecords` 只导出与当前已选内容匹配的版本，候选版本在 `memory_versions` 里只有哈希、没有内容，因此对端永远收不到另一份编辑。冲突要真正跨设备传播，需要 schema 9 增加候选内容表（sealed payload），并让导出按版本携带内容。记录见 [sync_conflict_finding_20261031](../artifacts/agent_os/next_stage/sync_conflict_finding_20261031.json)。这是本轮的实验结论，不是已完成项。

**进展（2026-10-31，端到端）**：两套不同 UID 的隔离安装经 127.0.0.1 完成一次完整交换：A 提供服务、B 拨入并合并，双方都得到两条合成记忆；随后 A 本地删除自己的记忆，再次交换后删除传播到 B，双方都不再持有该记忆且 B 的记忆保留。见 [sync_e2e_20261031](../artifacts/agent_os/next_stage/sync_e2e_20261031.json)。节点身份用固定合成种子，尚未接入配对记录；冲突选择、断网重试与回执仍未做。

**进展（2026-10-31，记录层）**：新增 `exportSyncRecords`/`mergeSyncRecords`：导出带版本的记忆与墓碑，合并时校验内容哈希、事务内应用较新内容、并发保留候选、墓碑删除并留标记。真机 4 项通过（较新记录应用、墓碑删除、并发不覆盖、导出→重建恢复），见 [sync_records_20261031](../artifacts/agent_os/next_stage/sync_records_20261031.json)。未带版本的旧记忆在导出时跳过，直到分配时钟。

**进展（2026-10-31，绑定密钥推导）**：绑定校验不再需要调用方传入对端公钥，改为从 PeerId 的 identity multihash 推导（`peer_public_key`），因此配对记录只需保存 PeerId。10 项宿主单测、两进程回环探针、真机的 `SYNC_HANDLER_EXCHANGE` 与 `SYNC_UNPAIRED_REJECTED` 均通过，见 [sync_peer_key_derivation_20261031](../artifacts/agent_os/next_stage/sync_peer_key_derivation_20261031.json)。

**进展（2026-10-31，会话层）**：传输支持多 peer 允许列表；JNI 增加 seed→PeerId/公钥、单次服务端会话（带 Java 回调）与单次客户端请求。隔离真机验证：两个种子派生不同 PeerId，服务端只允许对端、回调返回 `ack:hello`、客户端收到响应、未配对 peer 无响应。见 [sync_session_handler_20261031](../artifacts/agent_os/next_stage/sync_session_handler_20261031.json)。记录交换、manifest 差异、回执与两套安装的真实同步尚未实现。

### D1 受控热与续航测量

**目标**：在 A2 方法基础上对端侧模型负载做受控测量（拔电、冷却、固定提示集），区分空载与推理负载。

**完成判据**：有对照数据与限界；不把系统统计当作功率计结论。

**结果（2026-10-31）**：同一次测量中，端侧 1.5B 模型跑完一轮 50 题（约 4.5 分钟，26/50，与 D2 一致），整段负载窗口比基线多耗约 294 mAh/h，温度上升 2.6 °C、热状态未升级。这只能说明“一次模型负载的可测开销”，不能外推续航或长时间稳定性；设备起始满电、未控温、单次运行。

### D2 更大样本质量评测

**目标**：≥50 条固定合成提示（中文/英文/计算/JSON/清单/拒答），固定模型与参数，统计通过率与失败类型。

**完成判据**：报告含逐条结果、通过率、失败分类；测试包与模型副本清理。

**结果（2026-10-31）**：Qwen2.5-1.5B-Instruct Q4_0（SHA-256 与发布页一致）在 Pixel 上跑 50 条固定提示，**26/50 通过**：英文精确 9/10、中文精确 6/10、算术 9/10、严格 JSON 0/10、三行清单 2/10。JSON 失败全部是 ```json 代码围栏——去掉围栏后 10/10 可解析。单条耗时中位数 2.70 s（2.22–4.30 s，含逐条重新准备运行时）。见 [local_model_quality50_20261031](../artifacts/agent_os/next_stage/local_model_quality50_20261031.json)。逐条输出与失败样例都在收据里；测试包与设备上的模型副本已删除。

### D3 长上下文、多轮、并发与取消压力

**目标**：固定脚本测上下文增长、多轮对话、并发请求隔离、生成中取消；记录内存与失败模式。

**完成判据**：四类各有结果；内存采样方法与限界写清。

**结果（2026-10-31）**：长上下文——1874 字符可跑（18.1 s，输出精确 `DONE`），3754 字符被“context limit”拒绝，5674 与 9514 字符被“input exceeds the limit”拒绝；多轮——5.4 s 完成，第二轮精确返回 `DONE`；并发——两个请求只有一个执行（2.2 s 完成），另一个 9 ms 内被“Another local model request is running”拒绝，进程未崩溃；取消——500 ms 后调用 cancel，335 ms 返回部分输出（53 字符）。见 [local_model_stress3_20261031](../artifacts/agent_os/next_stage/local_model_stress3_20261031.json)。**限制**：单模型单次、无重复与控温；超过约 500 token 的提示直接被拒，因此未测长上下文质量；并发是应用层串行而非并行推理；取消只记录调用方返回时间，未证明原生推理线程何时停止。

### D4 正式应用内生成与保存全流程

**目标**：正式包内用已导入模型对合成目标生成待审核文稿，走完审核、保存、失败重试、取消。

**完成判据**：正式应用界面记录 + 文件核对；不涉及真实记忆。

**结果（2026-10-31）**：正式应用 0.6.14（已导入端侧模型）用合成目标 `SyntheticCampingChecklistUnder80WordsNoPersonalData`、零记忆选择生成草稿；界面显示“On-device model proposal · review before saving”，经系统保存位置写入 464 字节 Markdown，应用读回核验并显示 SHA-256 `6d0c6772…` 与时间；文件已删除。观察：模型清单重复了多行并明显超过“80 词”要求——与 D2 的结论一致，格式/长度约束不能依赖模型自律。见 [production_model_draft_20261031](../artifacts/agent_os/next_stage/production_model_draft_20261031.json)。

### E1 生产签名身份与托管决策

**目标**：决定生产签名身份（新密钥或沿用开发密钥的边界）、托管方式与轮换计划。

**完成判据**：用户签署的决策记录（可放在 `docs/`，不含私钥与口令）。

**结果（2026-10-31）**：用户选择 **A**——继续使用现有证书侧载，发布说明标注“开发密钥侧载”；确认恢复密钥独立保存并知晓丢失后果。进入商店或对外分发时按 C 重新决策。决定写入 [production_signing_decision.md](production_signing_decision.md) 第 5 节与[发布检查单](release_checklist.md)第 0 节。

**进展（2026-10-31）**：草稿 [production_signing_decision.md](production_signing_decision.md) 完成：现状与两套证书、四条风险、A/B/C 三个选项、建议（侧载阶段沿用现有密钥并标注“开发密钥侧载”，进入商店时切换新包名 + 新密钥 + 托管），以及待签署的四项。等待用户选择。

### E2 签名材料恢复演练

**目标**：用本地加密归档恢复的签名副本签一个测试 APK，验签通过；再销毁临时副本。

**完成判据**：恢复→签名→验签→清理四步记录。

**结果（2026-10-30）**：加密备份归档认证通过，恢复出 edge 与 agent_os 两套密钥；各自签发一份 0.6.14 候选的未签名副本并验签，证书摘要分别与备份记录和已安装的 Edge、Agent OS 一致；临时密钥材料与测试 APK 已删除，恢复出的 APK 未安装。见 [signing_recovery_drill_20261030](../artifacts/agent_os/next_stage/signing_recovery_drill_20261030.json)。第一次尝试因 macOS 钥匙串拒绝该条目而失败（exit 161），操作人放行后通过；轮换、撤销与第二设备恢复仍未演练。

### E3 威胁模型与独立审计准备

**目标**：写威胁模型（资产、对手、信任边界），划定首轮审计范围，联系外部审计方。

**完成判据**：文档 + 审计范围清单；实际审计到场后另记。

**进展（2026-10-31）**：[security_threat_model.md](security_threat_model.md) 完成：资产、六类对手、八类攻击面与现有缓解、六条残留风险、三段审计范围建议、审计方接触清单。实际审计未开始，故里程碑保持进行中。

### E4 发布检查单与回滚演练

**目标**：把发布检查单固化成脚本或清单；演练一次"装错版本→回滚到上一签名版本"（隔离包）。

**完成判据**：检查单可执行；回滚演练记录。

**结果（2026-10-30）**：检查单见 [release_checklist.md](release_checklist.md)。回滚演练：校验器拒绝“上一版版本号不低于候选”的候选（提示 Previous APK must be … lower version）；隔离包降到 versionCode 2 被系统拒绝（`INSTALL_FAILED_VERSION_DOWNGRADE`），已安装版本保持 3；同签名 versionCode 4 覆盖安装成功。结论：回滚必须用旧代码重建更高 versionCode 的修复版本，不能卸载或降级。见 [release_rollback_drill_20261030](../artifacts/agent_os/next_stage/release_rollback_drill_20261030.json)。

### F1 条件/分支步骤（模板 v4）

**目标**：在现有固定顺序模板上增加受限条件（例如"文件核验失败则停止"），不允许任意循环或插件。

**完成判据**：模板可读、旧模板兼容、隔离真机验收。

**结果（2026-10-31）**：新增 v4 模板与白名单条件 `max_bytes`（1–20000 字节）：编码带 `guard`，解码校验类型与范围，未知条件直接拒绝；v1–v3 模板保持可读。`createShareFollowup` 在创建分享草稿前评估条件，超限时抛错且不生成子任务，正好等于上限时放行。隔离真机 3 个用例通过（编码/解码与旧模板兼容、边界 100/101、端到端阻断与放行）。见 [workflow_guard_20261031](../artifacts/agent_os/next_stage/workflow_guard_20261031.json)。**限制**：条件只有 max_bytes 一种；尚无创建 v4 的界面（只能通过代码/测试）；日历后续路径未加守卫。

### F2 端侧规划器评测框架

**目标**：先建评测框架（固定任务集、评分），再决定是否用模型替代规则规划。

**完成判据**：框架与基线报告；决策记录。

**结果（2026-10-31）**：固定 11 条目标的规则规划器基线在隔离真机 11/11 通过（能力链顺序 + 固定收尾步骤）。方法、局限与决定写入 [planner_eval.md](planner_eval.md)：规则规划器继续作为默认，暂不引入模型规划，待 D2 的 ≥50 条质量数据出来后再对照。收据见 [planner_baseline_20261031](../artifacts/agent_os/next_stage/planner_baseline_20261031.json)。

### F3 多机型/多系统版本矩阵

**目标**：至少在第二台设备或模拟器上跑核心回归，记录差异。

**完成判据**：矩阵表 + 差异清单。

### F4 自动同步开关（默认关闭）

**目标**：在 C6 通过后提供默认关闭的开关，开启需二次确认与范围说明。

**完成判据**：默认关闭、开启路径与关闭路径都验收。

**结果（2026-10-31）**：正式应用代码加入同步入口（`SyncTransport`/`SyncRecords`、种子持久化、配对对话框显示本机同步 ID 并接受对端同步 ID、设置页“等待对端/同步现在”），在隔离安装 A/B 上用界面完成配对并同步：B 显示“同步完成；应用 0 条变更”，A 显示“对端已完成同步”。自动同步默认关闭，开启需二次确认，偏好 `sync_auto` 由 false→true→false 验证；开启后重新打开应用，对端在不点“同步现在”的情况下完成了一次同步。**过程中修复**：配对码此前按设备顺序派生，两台设备显示不同；已改为排序指纹 + 规范 nonce，双向一致。见 [sync_ui_20261031](../artifacts/agent_os/next_stage/sync_ui_20261031.json)。**限制**：两个节点都是隔离安装；同步库现已纳入正式构建与发布校验（[sync_packaging_20261031](../artifacts/agent_os/next_stage/sync_packaging_20261031.json)），但正式包内无法做双安装交换，端到端仍以隔离安装为准；本地库为空，UI 运行应用 0 条记录（记录收敛由 C6 的 23 项设备用例覆盖）；自动同步仅前台、每进程一次。

## 4. 执行批次

1. **批 1（本机/少量点按）**：A1 → A5 → A6 → B1 → B2 → A3
2. **批 2（在场操作）**：A4 → B3 → D4 → D2
3. **批 3（受控测量）**：A2 → D1 → D3
4. **批 4（真实数据，需授权）**：B4 → B5
5. **批 5（安全）**：E2 → E4 → E1
6. **批 6（同步）**：C1 → C2 → C5 → C3 → C4 → C6 → E3
7. **批 7（功能）**：F1 → F2 → F3 → F4

批 4、批 6 依赖用户授权或第二台设备；不可用时先做批 5、批 7 中不依赖它们的项。

## 5. 需要用户或外部条件的事项

| 事项 | 需要什么 | 影响 |
|---|---|---|
| 物理功耗结论 | 外接计量设备 + 受控环境 | A2、D1 |
| 第二台设备 | 另一台 Android 手机或可信模拟器 | C3、C4、C6、F3 |
| 真实数据读取 | 用户当场授权 + 指定范围 | B4、B5 |
| 生产签名身份 | 用户决策与密钥托管 | E1、E3 |
| 独立审计 | 第三方审计方 | E3 |

## 6. 进度记录

按时间倒序追加，每次只写"完成了什么 + 证据链接 + 还没做什么"。

- 2026-10-30：建立本文件；基线固定在 0.6.13（`9ea7909`）。
- 2026-10-31：**CI 中断**——自 19:42Z 起所有 job 无 runner、数秒内失败；重跑此前成功过的运行同样失败，判定为账户级 Actions 问题而非代码。本地 26 项宿主测试与 10 项 Rust 测试通过。恢复后需补跑 CI。
- 2026-10-31：端侧模型调研完成——[on-device-llm-shortlist-2026.md](on-device-llm-shortlist-2026.md)；关键结论：严格 JSON 0/10 主要是解码问题，llama.cpp 的 GBNF 约束解码优先于换模型。随后实测 MiniCPM5-2B 为 47/50（见 [minicpm5_quality_20261031](../artifacts/agent_os/next_stage/minicpm5_quality_20261031.json)）。
- 2026-10-31：输入类弹窗深色——新增 `Ui.styleContent`（输入框文字/提示/下划线随主题），配对、加密导出、解锁档案三个含输入框的弹窗改为深色自绘标题（[pairing_dark_themed](../artifacts/agent_os/next_stage/ui/pairing_dark_themed.png)、[export_passphrase_dark_themed](../artifacts/agent_os/next_stage/ui/export_passphrase_dark_themed.png)）。
- 2026-10-31：弹窗深色收尾——记忆建议、任务上下文、导入冲突三个弹窗也改为自绘标题/正文；含输入框的弹窗（导出口令、解锁档案、配对、云配置）保持浅色，因为深色输入框需要单独样式。已深色的确认类弹窗共 7 个。
- 2026-10-31：能力授权弹窗深色——`Ui.dialogBody` 统一自绘标题/正文，授权确认弹窗在深色下可读（[capability_grant_dark_themed](../artifacts/agent_os/next_stage/ui/capability_grant_dark_themed.png)）；云配置、导入确认等仍为浅色。
- 2026-10-31：系统弹窗深色（记忆相关）——记忆详情、删除确认、配对结果改为自绘标题/正文，深色下可读（[memory_delete_dark_themed](../artifacts/agent_os/next_stage/ui/memory_delete_dark_themed.png)）；能力授权、云配置等系统文案弹窗仍为浅色。
- 2026-10-31：TalkBack 全流程走查（完成）——用“点按聚焦 + KEYCODE_ENTER 激活”代替不稳定的双触，依次走通主屏 → 任务中心 → 返回 → 设置 → 配对设备 → 取消 → 控制台 → 审计日志；焦点框与节点标签均有截图。收据 [talkback_walkthrough_20261031](../artifacts/agent_os/next_stage/talkback_walkthrough_20261031.json)。
- 2026-10-31：TalkBack 走查（部分）——服务确认启用，焦点框在主屏标题、配对弹窗指纹文本与同步 ID 输入框上可见，节点树 65 项均有标签，双触一次成功从主屏进入任务中心；脚本化双触不稳定，未完成全流程。收据 [talkback_walkthrough_20261031](../artifacts/agent_os/next_stage/talkback_walkthrough_20261031.json)，截图 ui/talkback_focus_*.png。
- 2026-10-31：冲突解决可撤销——解决时不再删除被替换的版本，而是**先把它存为候选**，按钮文案也从“冲突版本”改为“待定版本”。设备上验证了来回切换：采用远端 → 内容变 `conflict remote value` → 仍显示 1 个待定版本（`conflict base value`）→ 采用它 → 内容回到 `conflict base value`。收据 [conflict_undo_20261031](../artifacts/agent_os/next_stage/conflict_undo_20261031.json)、截图 ui/conflict_undo.png。
- 2026-10-31：冲突解决 UI（通过）——记忆详情显示“N 个冲突版本”，弹窗列出冲突内容与“采用此版本”，点击后该记忆只剩 1 个版本、候选清空，并写审计 `memory_conflict_resolved`（库内 `26c667e9` 已验证）。过程中首测**崩溃**：`Unknown string key: common.close`——`T` 的严格性按设计生效，但暴露了“新增文案漏加键”的风险，因此补了 `test_string_keys.py`，把“代码里用到但目录里没有的键”变成测试失败。收据 [conflict_resolution_20261031](../artifacts/agent_os/next_stage/conflict_resolution_20261031.json)、截图 ui/conflict_resolution.png。
- 2026-10-31：冲突合并语义验证（通过）——`MergeConflictProbe` 用生产代码 `mergeSyncRecords` 合并一条同 id、不同 actor 时钟、不同内容的远端记录：`before=1 applied=0 after=2 candidate=true stored="conflict base value"`。即**不静默覆盖**、两个版本都保留、生成冲突候选。限制：未走传输层、未验证“选择哪版获胜”的审核流程。收据 [merge_conflict_20261031](../artifacts/agent_os/next_stage/merge_conflict_20261031.json)。
- 2026-10-31：配对拨号可能挂起——A 向 B 拨号后 `pair_dial start` 有日志，**20 秒超时后仍无结果行、也无异常**；另一次尝试返回 `session=null`。推测 `nativePairDial` 的超时只覆盖连接建立、不覆盖整个握手。影响：本轮想做的“双包冲突合并测试”没能开始。记录 [pair_dial_hang_20261031](../artifacts/agent_os/next_stage/pair_dial_hang_20261031.json)，下一步在 Java 侧加硬超时。
- 2026-10-31：回填迁移修复并验证——首次迁移只把 schema 升到 11、版本仍为 0，logcat 报 `getDatabase called recursively`（在 `onUpgrade` 里调用了会重开库的实例方法）。改成传入已打开的 database 句柄后重测：**schema 11、memories 2、memory_versions 2**。
- 2026-10-31：**同步缺陷修复**——新建记忆从不写 `memory_versions`，导致 `exportSyncRecords` 直接跳过、同步“成功”但没数据。修复：`createMemory` 在同一事务内写入版本行（actor 为每安装随机 id，clock 为创建时间）；schema 11 增加 `backfillMemoryVersions` 迁移。验证：修复后 A→B 传输 `applied=1`，B 的 `memories=1 memory_versions=1`。未验证：10→11 回填未在真实升级上跑过（测试包装新版时把旧数据清了）。收据 [memory_version_bug_20261031](../artifacts/agent_os/next_stage/memory_version_bug_20261031.json)。
- 2026-10-31：自动同步双包端到端（通过）——A/B 两包配对（确认码 038335，双方均显示 1 台），B 起同步服务后强制运行 A 的 4711 任务：首次 `failed: no response`，第二次 `completed with peer-5e4cca35c89b6376 applied=0`，审计同时记录两条。收据 [auto_sync_two_package_20261031](../artifacts/agent_os/next_stage/auto_sync_two_package_20261031.json)、截图 ui/auto_sync_two_package.png。限制：applied=0（无数据可合并）、仅同机回环。上一轮“A 不弹确认码”加日志后复现为**测试脚本误关**，不是产品缺陷。
- 2026-10-31：配对拨号不弹确认码（疑似缺陷）——干净状态下 B 起配对服务、A 用地址拨号，**B 弹出了确认码，A 始终没有**，表单保持填写状态。当前没有日志能区分“回调没触发”与“对话框被关掉”。记录 [pair_dial_no_code_20261031](../artifacts/agent_os/next_stage/pair_dial_no_code_20261031.json)，下一步先加日志再复现。
- 2026-10-31：配对窗口可延长 + 状态澄清——验证构建的配对服务窗口从 60 秒改为 300 秒（`SyncPanel.pairWindowMs`）；发现上一轮“B 侧没落库”是**界面未刷新**，重启后 B 显示 1 台已配对。但本轮探针在写入自己的配对前撤销了所有配对，把 A 与 B 的配对删掉了，所以跨包传输仍未完成。记录 [auto_sync_twopackage_round10](../artifacts/agent_os/next_stage/auto_sync_twopackage_round10.json)。
- 2026-10-31：自动同步拨号路径验证（部分）——新增测试专用 `AutoSyncProbe`：写入配对与游标、在同进程起一个 libp2p 服务端，再调用生产的 `AutoSync.runOnce`。结果 `outcome=completed ... applied=0 cursor=127.0.0.1:47960 ok:0`，证明“选配对 → 读游标 → 拨号 → 合并 → 回写游标”整条链路会执行。限制：探针服务端与应用的 peer id 相同（自拨），只证明接线，不证明多端语义。收据 [auto_sync_dial_20261031](../artifacts/agent_os/next_stage/auto_sync_dial_20261031.json)。
- 2026-10-31：自动同步端到端尝试（未完成）——新建 B 包清单并装好两个包，A 成功与 B 配对（SAS 550893），但 B 侧配对未落库（设置仍显示 0 台），导致 B 无法启动同步服务端，A 也就没有完成一次手动同步、无法写入游标。根因是同屏双包的 60 秒配对窗口在 adb 点击节奏下太短。记录 [auto_sync_pairing_attempt_20261031](../artifacts/agent_os/next_stage/auto_sync_pairing_attempt_20261031.json)。
- 2026-10-31：把修复回路接进应用——文稿重试时会把上次的校验失败原因写回提示（`strictPrompt(goal, memories, previousFailure)`），不再只是“再说一次”。
- 2026-10-31：内容质量实验（严格提示 vs 修复回路）——同一 10 例、grammar + 512 token：基线内容 **5/10**，加“不要复述示例/用真实日期/类型匹配”的严格提示升到 **6/10**，再加一轮“把失败项写回提示重生成”的修复后升到 **10/10**（4 例被修复）。结论：**校验 + 定向重生成**比单纯加强提示有效得多。数据 [json7_strict_prompt](../artifacts/agent_os/next_stage/json7_strict_prompt_20261031.json)、[json8_repair](../artifacts/agent_os/next_stage/json8_repair_20261031.json)。
- 2026-10-31：**Edge 应用同步改名**——`android/` 的 Traceform 应用改为 `com.inceptless.traceweave.edge`：97 个 Java 源文件迁移、清单与签名权限、`knownCerts` 引用、跨应用调用方白名单（`com.inceptless.traceweave` / `.actionsvalidation`）、JNI 符号（11 处）、security probe 包名、以及 `scripts/` 与 `tests/` 中 62 个文件。验证：agent_os 宿主测试 58 项通过；根 pytest **597 passed / 1 failed（既有问题，见下）/ 11 skipped**。
- 2026-11-14：**status 列出待处理任务**——新增 `pending_tasks`：每个有未完成步骤/可重试/待对账 effect 的任务，带 `task_id` 与 operation id。演练：模拟崩溃后 `pending_tasks=[{task_id:t1, open_steps:[0], effects_needing_reconciliation:[write-note]}]`。测试 `status_counts_effects_needing_reconciliation` 扩展（node 96 项）。**限制**：来自原子快照；顺序按状态映射；不替代 Proof 1。收据 `agent_os/build/pending-tasks-20261114/receipt.json`（本地）。
- 2026-11-14：**status 汇总未完成 effect**——新增 `open_steps`、`retryable_effects`、`effects_needing_reconciliation`；同时修复 status JSON 中重复键（`state_version`/`tombstones` 等）的遗留问题。演练：`--crash-after-write` 后 status 显示 open_steps=1、reconcile=1。新增测试 `status_counts_effects_needing_reconciliation`（node 测试 96 项）。收据 `agent_os/build/status-effects-20261114/receipt.json`（本地），状态矩阵与 README 已更新。
- 2026-11-14：**effect 文件 fsync**——`effect-execute` 写入后对文件 `sync_all`，再记录 `finish_effect` 与状态，降低「外部写入已发生但状态未落盘」的窗口。effect 相关 9 项测试通过；演练写入 7 字节、`verify` 通过（状态 `909abe28…`）。**限制**：仅本地文件 effect；外部能力无 fsync；不替代 Proof 1。收据 `agent_os/build/effect-fsync-20261114/receipt.json`（本地）。
- 2026-11-14：**原子写加 fsync**——`write_atomic` 现在写入后 `sync_all`、rename，并尽力 fsync 父目录；`state.bin` 也走同一路径。状态与 sidecar 在断电后更可靠；代价是 node 测试由约 65s 增至约 100s。演练 `verify` 通过（状态 `7029714f…`），95 项测试全过。**限制**：payload/effect 仍普通写；不替代 Proof 1。收据 `agent_os/build/fsync-20261114/receipt.json`（本地）。
- 2026-11-14：**sidecar 原子写**——`policy-history.json`、`http-audit.json`、`sync-seen.json`、`audit-segments.json` 统一走 `write_atomic`（临时文件 + rename），避免崩溃截断；演练中策略历史与链仍可解析，`verify` 通过（状态 `50d30e77…`）。node 95 项测试全过。**限制**：未 fsync；payload/effect 文件仍普通写；不替代 Proof 1。收据 `agent_os/build/atomic-sidecars-20261114/receipt.json`（本地）。
- 2026-11-14：**policy-show 汇总适配器集合**——输出新增 `adapter_allow` 与 `adapter_deny`，便于运维确认白/黑名单。新增测试 `policy_show_summarizes_adapter_sets`（node 测试 95 项）。**限制**：只读本地；墓碑元数据仍在 policy-history；不替代 Proof 1。收据 `agent_os/build/policy-show-20261114/receipt.json`（本地），状态矩阵与 README 已更新。
- 2026-11-14：**策略撤销墓碑**——`policy-unset` 写入 `policy_unset.<name>` 墓碑，合并后仍保持该策略被移除；`policy-set` 会清除墓碑以重新启用。演练：A 拒绝 alpha、B 撤销后合并，A 只剩墓碑且 alpha 重新可见。新增测试 `policy_unset_tombstone_survives_merge`（node 测试 94 项）。**限制**：本地 set 可清除墓碑；未获知墓碑的对端可短暂回弹；不替代 Proof 1。收据 `agent_os/build/unset-tombstone-20261114/receipt.json`（本地），状态矩阵与 README 已更新。
- 2026-11-14：**policy-unset**——新增 `policy-unset --name`：本地移除策略键、写审计与 `policy-history`（`unset:true`），不参与合并；演练中撤销 `deny_adapter.alpha` 后适配器重新可见。新增测试 `policy_unset_removes_a_local_deny`（node 测试 93 项）。**限制**：本地移除，仍可从仍持有 deny 的对端合并回来；不替代 Proof 1。收据 `agent_os/build/policy-unset-20261114/receipt.json`（本地），状态矩阵与 README 已更新。
- 2026-11-14：**adapter 拒绝名单**——新增 `deny_adapter.<id>` 策略（true-wins 合并）；`capabilities`/`run-plan` 过滤时 deny 优先于 allow，且拒绝项随 handoff 传播。演练：A 允许 alpha、B 拒绝 alpha，合并后 A 的 capabilities 不再列出 alpha、内置能力保留。新增测试 `adapter_denylist_overrides_allow_after_merge`（node 测试 92 项）。**限制**：仅适配器 id；不替代 Proof 1。收据 `agent_os/build/denylist-20261114/receipt.json`（本地），状态矩阵与 README 已更新。
- 2026-11-14：**adapter allowlist 合并**——A 允许 `alpha`、B 允许 `beta`，双向交换后两边都包含两个条目（true-wins）。新增测试 `adapter_allowlists_merge_across_nodes`（node 测试 91 项），状态矩阵同步。**注意**：合并会扩大允许集合，这是既有 true-wins 语义。收据 `agent_os/build/allowlist-merge-20261114/receipt.json`（本地）。
- 2026-11-14：**策略 true-wins 双向验证**——A 设 `require_signed_adapters=true`、B 设 false，双向 signed handoff 交换后双方均为 true。新增测试 `policy_true_wins_in_both_directions`（node 测试 90 项），状态矩阵同步。收据 `agent_os/build/policy-merge-20261114/receipt.json`（本地）。
- 2026-11-14：**合并对称性测试**——portable 新增 `merge_is_symmetric_for_its_inputs`：live/tombstone 与并发 live 版本在两种合并顺序下结果一致；portable 测试增至 38 项，README 同步修正为 state v5、38 项测试。收据 `agent_os/build/merge-symmetry-20261114/receipt.json`（本地）。
- 2026-11-14：**验收脚本使用固定工具链**——`portable_verify_all.sh` 优先 `rustup run 1.94.0 cargo`，可用 `TRACEWEAVE_RUST_TOOLCHAIN` 覆盖；无 rustup 时回退 PATH。演练输出 `PASS: tests and demos`。收据 `agent_os/build/verify-all2-20261114/receipt.json`（本地）。
- 2026-11-14：**一键本地验收**——新增 `agent_os/scripts/portable_verify_all.sh`：依次运行 portable 37 项、node 89 项测试与 continuity/HTTP/recovery 三个演练，输出 `PASS: tests and demos`。收据 `agent_os/build/verify-all-20261114/receipt.json`（本地）。
- 2026-11-14：**修复 HTTP 演练与节点锁冲突**——`portable_http_demo.sh` 原先在 serve 运行时撤销 A，自「所有命令共享节点锁」后会被拒；现改为先停止 serve、撤销 A、再重启 serve 验证后续 push 被拒。三个演练脚本重新 PASS；状态矩阵文档同步更新（node 89 项、新增固定/只读/恢复审计等条目）。收据 `agent_os/build/http-demo-lock-fix-20261114/receipt.json`（本地）。
- 2026-11-14：**链头与 handoff 交叉校验**——`sync-url --expected-audit-head` 现在既比对 `/status`，也校验 handoff 自带审计链头（`handoff audit head mismatch`）；为保持两者一致，`/handoff` 的审计事件改为在构建/导入**之后**记录。演练：固定链头导入成功，A 服务后审计条数 2，`verify` 通过（状态 `08400cf2…`）。`sync-url` 测试 5 项、node 89 项全过。**限制**：纵深防御；签名仍是权威；不替代 Proof 1。收据 `agent_os/build/head-crosscheck-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**设备固定与签名者交叉校验**——`sync-url --expected-device-id` 除在 `/status` 阶段比对，还在导入时校验 handoff 签名设备（`handoff signer mismatch`），防止 peer 换签名者。`sync-url` 相关测试 5 项通过（node 89 项）。**限制**：正常流程中 status 与签名者一致，此检查为纵深防御；签名仍是权威；不替代 Proof 1。收据 `agent_os/build/signer-crosscheck-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**客户端固定远端设备**——`sync-url --expected-device-id ID` 先从 `/status` 校验设备 id，不匹配则在导入前拒绝，可与链头固定组合。演练：错误设备被拒；正确设备导入 1 条记忆，`verify` 通过（状态 `3cc6c5b8…`）。测试 `sync_url_pins_the_remote_audit_head` 扩展（node 89 项）。**限制**：设备 id 来自 `/status`，签名校验仍是 handoff 的权威；不替代 Proof 1。收据 `agent_os/build/remote-device-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**status/challenge 纯只读**——两者不再写本地 `http-audit.json` 或 canonical 审计链，只有 `/handoff` 请求被审计；远端链头固定的探测因此不会改变被固定的头。演练：`/status` 前后链头相同（`df573cf7…`），`verify` 通过（状态 `352ae7f8…`）。测试 `sync_url_pins_the_remote_audit_head` 增加断言（node 89 项）。**限制**：`/handoff` 仍写链；不替代 Proof 1。收据 `agent_os/build/readonly-status-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**客户端固定远端链头**——`sync-url --expected-audit-head HEX` 先从 `/status` 读取远端链头，不匹配则在导入前拒绝；同时 canonical 审计仅记录 `/handoff` 请求（`/status`、`/challenge` 只写本地审计）。演练：错误链头被拒且本地 memories 0；正确链头导入 1 条记忆，`verify` 通过（状态 `e195e42c…`）。新增测试 `sync_url_pins_the_remote_audit_head`（node 测试 89 项）。**限制**：链头经 `/status` 读取而非 handoff 本身；不替代 Proof 1。收据 `agent_os/build/remote-head-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**审计链头固定**——`verify-state --expected-head HEX` 在不匹配时拒绝（`audit head mismatch`），匹配时输出 `head_matches:true`。测试 `verify_state_checks_an_envelope_offline` 扩展（node 88 项）。**限制**：期望链头需带外分发；固定只证明链连续性，不证明来源；不替代 Proof 1。收据 `agent_os/build/expected-head-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**verify-state 报告审计链头**——离线校验输出 `audit_head`，与 `status` 的链头一致（`df573cf7…`），便于比对封套与在线状态。测试 `verify_state_checks_an_envelope_offline` 增加断言（node 88 项）。**限制**：链头来自封套而非在线节点，不证明来源；不替代 Proof 1。收据 `agent_os/build/verify-state-head-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**status 汇总扩展**——新增 `state_version`、`active_devices`、`revoked_devices`、`tombstones`、`policies`，便于终端面板观察基底状态。新增测试 `status_reports_substrate_summary`（node 测试 88 项）。**限制**：汇总读自原子快照；策略仅当前映射非历史；不替代 Proof 1。收据 `agent_os/build/status-summary-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**恢复后执行真实 effect**——恢复演练在重新授权后调用 `effect-execute` 写入 `effects/note.md`，并验证重复执行被拒（不覆盖既有文件），随后完成任务。演练 PASS。**限制**：effect 是本地文件写入；不替代 Proof 1。收据 `agent_os/build/recovery-demo4-20261114/receipt.json`（本地）。
- 2026-11-14：**恢复后继续任务**——`portable_recovery_demo.sh` 在恢复后执行 `authorize` + `complete-step`，任务从 `needs_authorization:true` 变为 `completed` 且 `needs_authorization:false`，证明恢复后任务可继续（不重放外部副作用）。演练 PASS，收据 `agent_os/build/recovery-demo3-20261114/receipt.json`（本地）。**限制**：演示直接标记完成，不重放文件 effect；不替代 Proof 1。
- 2026-11-14：**恢复演练覆盖三种输入**——`portable_recovery_demo.sh` 在原有封套恢复之外，新增签名 handoff 与加密 handoff 两个恢复场景，各自校验 memories=1、revoked=1。CI 因此覆盖封套/TWPH1/TWPH3 三条恢复路径。**限制**：三种场景共用同一恢复秘密；handoff 场景不继续任务；不替代 Proof 1。收据 `agent_os/build/recovery-demo2-20261114/receipt.json`（本地）。
- 2026-11-14：**从加密 handoff 恢复**——`recover --passphrase` 接受 `TWPH3`：解密、校验签名者与审计链、核对身份根后采纳。演练：错误口令被拒；正确口令恢复 memories 1、audit 2、revoked 1、grants 0，`verify` 通过（状态 `2201cfff…`）。新增测试 `recovery_accepts_a_sealed_handoff`（node 测试 87 项）。**限制**：seal 口令与恢复秘密分离；签名者仍需 active；不替代 Proof 1。收据 `agent_os/build/recover-sealed-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**错误体结构化**——`sync-url` 从 JSON 错误体提取 `error` 字段，输出 `handoff request rejected: HTTP/1.1 401 Unauthorized: unauthorized`，不再附带原始 JSON。测试 `sync_url_reports_http_errors` 增加断言（node 86 项）。**限制**：非 JSON 体原样传出；状态行保持原样；不替代 Proof 1。收据 `agent_os/build/http-errors2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 错误可诊断**——`sync-url` 在导入前检查响应状态，非 200 返回 `handoff request rejected: <status>: <body>`。演练：错误 token 得到 `HTTP/1.1 401 Unauthorized` 明确错误，`verify` 通过（状态 `b28b52c1…`）。新增测试 `sync_url_reports_http_errors`（node 测试 86 项）。**限制**：错误体原样附上；只有 200 视为成功；不替代 Proof 1。收据 `agent_os/build/http-errors-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**加密 push**——`serve --seal-passphrase P` 时，`sync-url --passphrase P --push` 发送 `TWPH3`；服务端解密、校验绑定设备后导入。演练：加密 push 成功（pushed、合入 1 条记忆）；错误口令在 sealed GET 阶段即被拒。新增测试 `sealed_push_is_accepted`（node 测试 85 项）。**限制**：服务端需配置 seal 口令；绑定仍依赖 handoff 内设备签名；不替代 Proof 1。收据 `agent_os/build/sealed-push-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**恢复保留审计链并记录链头**——恢复后新节点沿用备份的审计链，并追加 `recovered:<device>:<backup head>`；演练中 memories 2、audit 3，`verify` 通过（状态 `efe56b70…`），签名审计段 3 条、链头 `274fd243…`。测试 `recovery_accepts_a_signed_handoff` 增加审计断言（node 84 项）。**限制**：新条目记录链头而非条目内容；链从备份序号继续；不替代 Proof 1。收据 `agent_os/build/recover-audit-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**恢复要求签名者为 active**——`recover` 不再只看签名者是否登记，而要求其在备份身份册中处于 active；自我撤销后的签名被拒（`backup signer is not an active device of the backup`）。合法恢复演练仍 PASS。测试 `recovery_refuses_an_unenrolled_signer` 更新期望（node 84 项）。**限制**：以备份册为准，非恢复节点册；封套无签名者；不替代 Proof 1。收据 `agent_os/build/recover-active-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**恢复前校验审计链与签名者**——`recover` 先验证备份审计链，再要求 handoff 的签名设备出现在备份的身份册中；外来签名被拒（`backup signer is not enrolled in the backup`）。恢复演练仍 PASS；新增测试 `recovery_refuses_an_unenrolled_signer`（node 测试 84 项）。**限制**：只检查是否登记、不检查当前信任；封套路径无签名者；不替代 Proof 1。收据 `agent_os/build/recover-checks-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**可从 handoff 恢复**——`recover` 除 `TWPN` 封套外，现接受 `TWPH1/2/3`：验签、校验身份根、采纳状态（丢弃 grants）。演练：B 用同恢复秘密从 A 的签名 handoff 恢复（memories 1、grants 0、revoked 1），A 之后 handoff 被拒，`verify` 通过（状态 `bf07d1fd…`）。新增测试 `recovery_accepts_a_signed_handoff`（node 测试 83 项）。**限制**：需相同恢复秘密；仍丢弃授权；TWPH1 为明文；不替代 Proof 1。收据 `agent_os/build/recover-handoff-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**并发连接上限**——`serve --max-connections N`（默认 32）在超出时返回 `503 Service Unavailable`，连接结束/超时后释放槽位。演练：占满 1 个槽位时第二个请求得到 503；槽位超时释放后 `sync-url` 成功导入，`verify` 通过（状态 `2e24cfd3…`）。新增测试 `serve_caps_concurrent_connections`（node 测试 82 项）。**限制**：按进程计、非队列；空闲连接占用槽位直到超时；每连接仍创建线程；不替代 Proof 1。收据 `agent_os/build/conn-cap-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 协议版本协商**——`serve` 接受 `X-Traceweave-Protocol: 1`（缺省视为 1），其他值返回 `400 unsupported http protocol version`；`sync-url` 请求带版本头。演练：版本 999 得到 400，v1 请求正常导入，`verify` 通过（状态 `ab2088a7…`）。新增测试 `serve_rejects_unknown_protocol`（node 测试 81 项）。**限制**：仅 HTTP 传输层版本，state/identity 版本另计；缺省兼容 v1；不替代 Proof 1。收据 `agent_os/build/protocol-version-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**协议自描述**——新增 `traceweave-node protocol`：输出 state/identity 版本、`TWPN1/2`、`TWPH1/2/3`、`TWAS1`、特性开关与能力 id，便于其他适配器检查兼容性。测试 `protocol_lists_wire_contracts`（node 测试 80 项）。**限制**：静态清单，不做运行时协商，也不含 Android 适配器能力；不替代 Proof 1。收据 `agent_os/build/protocol-20261114/receipt.json`（本地），架构文档与 PC-3 记录已更新。
- 2026-11-14：**export/audit 也可在服务中运行**——`export`、`audit`、`audit-export` 改用只读打开；演练中 serve 运行时成功导出 Argon2id 封套（1102 B）并读取审计（length 0、verified），`verify` 通过（状态 `552975ad…`）。测试 `commands_cannot_write_a_served_node` 扩展（node 79 项）。**限制**：导出的是最后一次原子 rename 的快照；不替代 Proof 1。收据 `agent_os/build/readonly-export-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**读命令不阻塞于服务锁**——`Node::save` 改为临时文件 + 原子 rename；新增 `Node::open_readonly`（不取锁，读最后一个完整快照），用于 `show`/`status`/`task-list`/`conflicts`/`verify` 等。演练：serve 期间写被拒，但 `show`/`status` 正常返回 memories=0，`verify` 通过（状态 `36925dc5…`）。测试 `commands_cannot_write_a_served_node` 扩展（node 79 项）。**限制**：读到的是最后一次 rename 的快照；部分命令仍取锁；flock 仅 Unix；不替代 Proof 1。收据 `agent_os/build/readonly-lock-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**所有命令共享节点锁**——`Node::open` 默认取目录排他锁，`serve` 取锁后用 `Node::open_unlocked`；因此服务期间其他命令无法写同一目录（`another process is serving this node`），停止后恢复。演练：服务中 `add-memory` 被拒，停止后写入成功（memory 1），`verify` 通过（状态 `a7abe079…`）。新增测试 `commands_cannot_write_a_served_node`（node 测试 79 项）。**限制**：读命令也被排他锁阻塞；flock 仅 Unix；不替代 Proof 1。收据 `agent_os/build/served-lock-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 审计可复现**——canonical 审计 payload 改用稳定对端（`127.0.0.1`）而非临时端口；同一初始状态的两个副本各接受一次 GET 后，`verify` 状态哈希相同（`df18e805…`）。本地 `http-audit.json` 仍保留完整 `remote`。新增测试 `http_audit_payload_is_reproducible`（node 测试 78 项）。**限制**：复现需要相同初始字节/时间戳；不替代 Proof 1。收据 `agent_os/build/audit-repro-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 事件进入 canonical 审计链**——授权请求在本地 `http-audit.json` 之外，向状态审计链追加 `http:<label>:<method>:<path>:<remote>:<body digest>`。演练：审计 1→2、`http_requests=1`，`verify` 通过（状态 `0d0f4830…`），签名的审计段 2 条、链头 `ad0816d0…`。测试 `serve_audits_token_labels` 扩展（node 77 项）。**限制**：payload 含临时远端端口，故状态逐次不同；同时写本地文件与链；不替代 Proof 1。收据 `agent_os/build/http-canonical-audit-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 审计细化**——`http-audit.json` 增加 `remote`（对端地址）与 `body_sha256`（有请求体时）；演练中 GET 记录 remote、POST 记录 remote + body 摘要 `7589308b…`，`verify` 通过（状态 `59967829…`）。测试 `serve_audits_token_labels` 与 `token_device_binding_guards_push` 扩展断言（node 77 项）。**限制**：摘要针对原始请求体而非合并后状态；审计文件为本地未签名；不替代 Proof 1。收据 `agent_os/build/http-audit2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**节点目录排他锁**——`serve` 对 `<dir>/.node.lock` 取 `flock` 排他锁，第二个 serve 被拒（`another process is serving this node`）；进程退出后锁释放，可重新启动；`verify` 通过（状态 `58345d51…`）。新增测试 `serve_takes_an_exclusive_node_lock`（node 测试 77 项）。**限制**：advisory flock、仅 Unix；其他 CLI 命令不取锁；不替代 Proof 1。收据 `agent_os/build/node-lock-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**`serve` 并发处理**——每个连接一个线程，节点状态用进程内互斥锁串行化，challenge 表加锁共享；`--once` 仍单请求。演练：保持空闲连接时 `sync-url` 仍以 27ms 完成，合入 1 条记忆，`verify` 通过（状态 `f93c357d…`）。新增测试 `serve_handles_connections_concurrently`（node 测试 76 项）。**限制**：线程无上限、无跨进程文件锁；不替代 Proof 1。收据 `agent_os/build/concurrent-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**三个演练脚本纳入 CI**——`portable-core` 任务在原有 continuity demo 后新增 `portable_http_demo.sh`（loopback HTTP、签名挑战、撤销）与 `portable_recovery_demo.sh`（同一身份根恢复、撤销旧设备、权限不继承），使三类证据在每次 CI 中重复生成。**限制**：CI 只验证回环/本地场景；不替代 Proof 1（仍 `BLOCKED_BY_HARDWARE`）。
- 2026-11-14：**一键恢复演练脚本**——`agent_os/scripts/portable_recovery_demo.sh`：A/B 由同一恢复秘密派生同一身份根；B 恢复 A 的加密备份并撤销 A，得到 memories=1、tasks=1、grants=0、revoked=1，任务 `needs_authorization:true`；A 之后的 handoff 被拒，B `verify` 通过。演练输出 `PASS`（历史迁移、权限不继承、旧设备失效）。**限制**：需要相同恢复秘密（命令行传入）；grant 被丢弃而非迁移；不替代 Proof 1。收据 `agent_os/build/recovery-demo-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**一键 HTTP 演练脚本**——`agent_os/scripts/portable_http_demo.sh`：A 在 loopback 上以「绑定设备 token + 签名挑战」提供状态，B 拉取并 push；A 撤销 B 后拒绝其下一次 push。演练输出 `PASS`：双方各 2 条记忆、撤销后 push 被拒、双方 `verify` 通过。**限制**：使用回环 HTTP、演示 token/时间戳；需要预构建 `traceweave-node`；不替代 Proof 1。收据 `agent_os/build/http-demo-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**请求体上限**——`serve --max-body-bytes N`（默认 1 MiB）按 `Content-Length` 拒绝过大请求，返回 `413 Payload Too Large` 并继续服务。演练：声明 4096 字节（上限 1024）得到 413；随后 `sync-url` 仍合入 1 条记忆，`verify` 通过（状态 `346b7bee…`）。新增测试 `oversized_request_body_is_rejected`（node 测试 75 项）。**限制**：只检查 `Content-Length`，chunked 客户端未完全防护；不替代 Proof 1。收据 `agent_os/build/body-cap-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**serve 的连接超时**——`serve --io-timeout-seconds N`（默认 10s，最小 1s）为接受的连接设置读写超时；空闲连接被丢弃，不再阻塞单线程服务。演练：持有空闲连接 1.2s 后 `sync-url` 仍成功合入 1 条记忆，`verify` 通过（状态 `1a26a04a…`）。新增测试 `idle_connection_does_not_block_serve`（node 测试 74 项）。**限制**：serve 仍单线程，慢客户端只会被断开而非并发处理；不替代 Proof 1。收据 `agent_os/build/io-timeout-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP GET 的签名挑战**——`serve --require-device true` 要求 `GET /handoff` 携带 `X-Traceweave-Device/Nonce/Signature`；`GET /challenge` 发一次性 nonce（60s TTL），`sync-url --sign-requests true` 自动完成挑战签名。演练：未签名 GET 被拒（403）；签名 GET 合入 1 条记忆，`verify` 通过（状态 `c59a0e8e…`）。期间发现并修复：`sync-url` 在挑战前多开了一个空闲连接，卡住单线程 serve；现只连接一次。新增测试 `signed_challenge_guards_get_handoff`（node 测试 73 项）。**限制**：nonce 仅内存、一次性、60s；只有已登记且 active 的设备能签；GET 绑定需 `--require-device`（POST 绑定独立）；不替代 Proof 1。收据 `agent_os/build/signed-challenge-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**token 绑定设备身份**——token 条目支持 `label:secret:device_id`；`serve` 对 `POST /handoff` 校验 handoff 的签名设备是否等于绑定设备，否则 403；`sync-url` 现在会检查 push 响应状态。演练：绑定 B 时 push 成功（合入 1 条记忆）；绑定其他设备时 push 被拒（`HTTP/1.1 403 Forbidden`），`verify` 通过（状态 `54e62b9d…`）。新增测试 `token_device_binding_guards_push`（node 测试 72 项）。**限制**：绑定只作用于 push（GET 无客户端身份）；绑定时必须是 TWPH1 签名 handoff；设备需已登记；不替代 Proof 1。收据 `agent_os/build/token-binding-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 审计查询**——新增 `audit-http --dir [--limit N]`：按 token label 汇总 `http-audit.json` 并列出最近请求；`status` 增加 `http_requests`。演练：count 1、`phone:1`、最近 `/handoff`，`status.http_requests=1`，`verify` 通过（状态 `2d8a09d6…`）。测试 `serve_audits_token_labels` 扩展覆盖（node 71 项）。**限制**：计数来自本地文件而非 canonical 状态；不记录远端地址/请求摘要；不替代 Proof 1。收据 `agent_os/build/token-labels-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**带标签的 token 与 HTTP 访问审计**——token 条目支持 `label:secret`；`serve` 匹配后在 `<dir>/http-audit.json` 记录 `{at, token_label, method, path}`（不记录 secret）。演练：tokens 文件含 `phone`/`laptop`，用 phone token 请求 `GET /handoff`，审计记录 label=phone，B 导入 1 条记忆，`verify` 通过（状态 `57f29c77…`）。新增测试 `serve_audits_token_labels`（node 测试 71 项）。**限制**：label 是本地元数据、未绑定设备身份；仅记录 method/path/time；loopback HTTP；不替代 Proof 1。收据 `agent_os/build/token-labels-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**多 Bearer token**——`serve` 支持 `--tokens "a,b"` 与 `--tokens-file PATH`（0600/0400），任一匹配即授权；token 仍至少 16 字符。演练：serve 配置两个 token（端口 48235，1 个请求），sync-url 使用第二个 token 导入 1 条记忆，`verify` 通过（状态 `6b967dc0…`）。新增测试 `serve_accepts_multiple_tokens`（node 测试 70 项）。**限制**：token 明文比较；`--tokens-file` 权限检查仅 Unix；无按 token 撤销/身份绑定；不替代 Proof 1。收据 `agent_os/build/multi-token-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Bearer token 来源：env / 私有文件 / Keychain**——新增 `token_option`：`--token`、`--token-env NAME`、`--token-file PATH`（Unix 要求 0600/0400）、`--token-keychain SERVICE`；`serve` 与 `sync-url` 共用，token 至少 16 字符。演练：0600 token 文件供 serve 与 sync-url 使用（端口 48234，1 个请求），导入 1 条记忆，`verify` 通过（状态 `2428c2e0…`）。新增测试 `sync_url_sends_a_token_from_a_file`（node 测试 69 项）。**限制**：文件权限检查仅 Unix；env 暴露给进程环境；`--token` 兼容但可见于 argv；不替代 Proof 1。收据 `agent_os/build/token-file-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**口令来源：macOS Keychain**——`--passphrase-keychain SERVICE [--passphrase-account ACCOUNT]` 通过 `security find-generic-password` 读取口令；仅 macOS，节点不创建钥匙串条目。演练：临时 Keychain 条目导出 Argon2id（1525 B）→ 导入 1 条记忆 → 删除条目，`verify` 通过（状态 `45a2890c…`）。新增 macOS-only 测试 `passphrase_can_come_from_the_keychain`（node 测试 68 项）。**限制**：仅 macOS；条目需预先存在；默认 account 为 `traceweave`；不替代 Proof 1。收据 `agent_os/build/keychain-pass-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**口令来源：env / 私有文件**——新增 `passphrase_option`/`require_passphrase`：支持 `--passphrase-env NAME` 与 `--passphrase-file PATH`（Unix 下要求 0600/0400，组/其他可读即拒绝）；已接入 export/import/import-sealed/seal-handoff/sync/sync-url/verify-state/serve 的 seal 口令。演练：0600 文件导出 Argon2id（1528 B）→ 同文件导入 1 条记忆；改为 0644 后导出被拒（`passphrase file must not be readable by group or others`），`verify` 通过（状态 `ed93da78…`）。新增测试 `passphrase_file_must_be_private`（node 测试 67 项）。**限制**：文件权限检查仅 Unix；env 仍暴露给进程环境；`--passphrase` 兼容但仍可见于 argv；不替代 Proof 1。收据 `agent_os/build/passfile-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**HTTP 上的 sealed handoff**——`serve --seal-passphrase P` 在 `GET /handoff` 返回 `TWPH3`；`sync-url --passphrase P` 解密导入。演练：48233 端口处理 1 个请求（sealed），B 合入 1 条记忆，`verify` 通过（状态 `bcc74034…`）。新增测试 `sync_url_pulls_a_sealed_handoff`（node 测试 66 项）。**限制**：口令作为 serve 的命令行参数（本机进程可见）；仅 loopback + Bearer token，无 TLS；不替代 Proof 1。收据 `agent_os/build/http-sealed-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**loopback HTTP 传输**——新增 `serve --dir D --port P --token T [--once true]`（`GET /handoff`、`POST /handoff`、`GET /status`，强制 Bearer token ≥16 字符）与 `sync-url --dir D --url http://127.0.0.1:P --token T [--push true]`（拉取并可选推送签名 handoff）。演练：serve 在 48232 端口处理 1 个请求；B `sync-url` 合入 1 条记忆；`verify` 通过（状态 `82999974…`）。新增测试 `sync_url_pulls_a_handoff`（node 测试 65 项）。**限制**：仅 loopback、无 TLS；served handoff 是 `TWPH1` 明文签名；serve 单线程、`--once` 只处理一个请求；不替代 Proof 1。收据 `agent_os/build/http-sync-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**邮箱同步发布（publish）**——`sync --publish true` 把本节点的签名 handoff（默认 `TWPH1`，有口令时 `TWPH3`）写入 mailbox，按 canonical 摘要变化才重发；以 `device_id-` 前缀识别并跳过自己的文件。演练：A 发布 1 个 `.twph`；B 导入 1 条记忆；A 再读时该文件为 `own_handoff`；B `verify` 通过（状态 `61b0ef43…`）。新增测试 `sync_publish_writes_a_handoff`（node 测试 64 项）。**限制**：发布的是设备签名的明文/加密状态；靠文件名前缀识别自发布；仅摘要变化才重发；不替代 Proof 1。收据 `agent_os/build/sync-publish-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**邮箱同步 watch 模式**——`sync --watch true --interval-seconds N [--max-runs N]` 循环扫描本地 mailbox，仍按 SHA-256 去重；`--max-runs` 便于测试。演练：2 轮，首轮导入 1 条、次轮 `already_seen`，`verify` 通过（状态 `0e85c972…`）。新增测试 `sync_watch_runs_bounded`（node 测试 63 项）。**限制**：只监听本地目录、无网络传输；无信号处理（进程终止即停）；被拒文件每轮重试；不替代 Proof 1。收据 `agent_os/build/sync-watch-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**邮箱同步（一次性）**——新增 `sync --dir D --mailbox DIR [--passphrase P]`：扫描目录中的 `.twph/.twph3`，对签名/加密 handoff 走统一导入路径（`import_handoff_bytes`），按文件 SHA-256 在 `sync-seen.json` 去重；输出每文件 imported/already_seen/refused。演练：A 签名 handoff 放入 mailbox，B 首次 sync 导入 1 条记忆，第二次 `already_seen`、导入 0，`verify` 通过（状态 `ef83f510…`）。新增测试 `sync_imports_mailbox_handoffs_once`（node 测试 62 项）。**限制**：一次性、无 watch/网络守护；只处理两种扩展名；被拒文件不标记 seen；信任需预先建立；不替代 Proof 1。收据 `agent_os/build/sync-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**三节点协同演练**——A/B 互相 `sign-handoff` 后各持有 2 条记忆（收敛）；C 独立 `audit-verify` A 的 TWAS1（3 条记录）并 `audit-import` 记录（C 审计 1 条）；A 撤销 B 后，B 新签 handoff 被拒（`handoff device is revoked at …`），`verify` 通过（状态 `b081590e…`）。新增测试 `three_node_exchange_converges_and_revocation_stops_it`（node 测试 61 项）。**限制**：协同靠手动签名 handoff，无网络守护进程；撤销只在执行节点生效；C 只记录 A 的链头；不替代 Proof 1。收据 `agent_os/build/three-node-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**TWPH1 签名 handoff + 离线校验**——抽出 `open_signed_handoff` 供 `import-signed` 与 `verify-state` 共用；新增 `sign-handoff`（节点用 device key 签 TWPH1 明文状态）。演练：A `sign-handoff`（1666 B，magic `TWPH1`，state sha256 `5739f566…`），B `verify-state --dir` 显示 `signed:true`、设备 active、state v5；B `import-signed` 合入 1 条记忆，`verify` 通过（状态 `e7ce2da0…`）。新增测试 `verify_state_checks_a_signed_handoff`、`node_signed_handoff_imports_and_verifies`（node 测试 60 项）。**限制**：`sign-handoff` 是明文，加密请用 `seal-handoff`；`--dir` 是本地视角；撤销前签发仍按历史接受；不替代 Proof 1。收据 `agent_os/build/twph1-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**离线校验 sealed handoff**——`verify-state` 现识别 `TWPH2`/`TWPH3`：解密 + 验证设备签名，`--dir` 时报告本地身份册中的登记/撤销状态。演练：已登记设备 `signed:true`、`active:true`；撤销后 `active:false`、`revoked:true`；撤销前签发的 handoff 仍可导入（历史数据，按设计），撤销后签发的被拒（`handoff device is revoked at …`），`verify` 通过（状态 `bcf1672d…`）。抽出 `open_sealed_handoff` 供导入与离线校验共用；测试 `argon2_sealed_handoff_roundtrips` 扩展（node 58 项）。**限制**：`--dir` 只是本地视角；签名证明完整性与持钥，不证明当前信任；不替代 Proof 1。收据 `agent_os/build/verify-sealed-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**离线校验状态封套**——新增 `verify-state`：解密、解析并校验 canonical/版本/审计链，报告记忆/tombstone/任务/grant/策略/审计数与 `signed:false`，不修改本地状态。演练：v5 封套显示 1 记忆、1 tombstone、1 任务、4 条审计且 `audit_verified:true`；错误口令与篡改密文均被拒。新增测试 `verify_state_checks_an_envelope_offline`（node 测试 58 项）。**限制**：TWPN 加密但不签名（来源需 sealed/signed handoff）；只报告摘要；不替代 Proof 1。收据 `agent_os/build/verify-state-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**TWPH3：Argon2id sealed handoff**——新增 `seal-handoff`：与 `TWPH2` 相同的签名 framing，但用 Argon2id（m=19456, t=2, p=1）派生密钥；`import-sealed` 按 magic 同时接受 `TWPH2`/`TWPH3`。测试中发现并修复：seal 最初用 identity key 签名，导致「device not enrolled」；改用 enrolled device key。演练：1698 B、magic `TWPH3`、state sha256 `b4a2e842…`，导入 1 条记忆，错误口令被拒，`verify` 通过（状态 `10463884…`）。新增测试 `argon2_sealed_handoff_roundtrips`（node 测试 57 项）。**限制**：TWPH3 由节点产生，Android 仍是 TWPH2/PBKDF2；KDF 参数固定在版本里；不替代 Proof 1。收据 `agent_os/build/twph3-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v12：Android 导出策略**——Track B 导出器新增复选框「Require a model grant on resume (strict synthesis)」；勾选后 canonical v5 携带 `policies.strict_synthesis=true`。真机 sealed 导出（1601 B，state sha256 `ad69ca66…`，文件 sha256 `d5af1d2c…`），Mac 导入后 state v5、策略为 true、2 记忆 + 2 任务，`verify` 通过（状态 `48bb19b1…`）；随后还原 0.1.5。新增 portable 测试 `version_five_policy_state_is_canonical`（portable 37 项、node 56 项）。**限制**：只暴露 strict_synthesis；复选框是恢复偏好而非 Android 侧强制；TWPH2 仍 PBKDF2；不替代 Proof 1。收据 `agent_os/build/proofh-v12-policy-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**策略变更历史**——`policy-set` 支持 `--reason`/`--at`，追加到本地 `policy-history.json`；新增 `policy-history` 命令。演练：`strict_synthesis=true`（"no external models"）与 `allow_model.ollama:qwen2.5:1.5b=true`（"approved small model"）两条记录，`status` 显示审计 2 条、两项策略生效，`verify` 通过（状态 `e09c6142…`）。新增测试 `policy_history_records_changes`（node 测试 56 项）。**限制**：`policy-history.json` 是本地文件、不随状态迁移；审计链只存哈希；无回滚命令；不替代 Proof 1。收据 `agent_os/build/policy-history-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**外部适配器允许列表策略**——`policy-set --name allow_adapter.<id>` 形成适配器白名单；`capabilities` 隐藏未列出的外部适配器，`run-plan` 将其视为不可执行。演练：adapters.json 含 `allowed.echo` 与 `blocked.true`，只允许前者；capabilities 外部能力仅 `allowed.echo`；`blocked.true` 任务被跳过（`not executable by run-plan`），`allowed.echo` 任务 `completed`，`verify` 通过（状态 `77ff4283…`）。新增测试 `adapter_allowlist_hides_and_refuses_other_adapters`（node 测试 55 项）。**限制**：白名单用布尔策略编码；不影响编译期能力；未列出的适配器仍在 adapters.json 内；不替代 Proof 1。收据 `agent_os/build/adapter-allowlist-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v11：Android 导出 v5**——Track B 生产/验证导出器改为 `version:5`；真机应用内 sealed 导出（1565 B，state sha256 `e4fbd830…`，生产指纹 `544a9e2e…`），Mac `import-sealed` 后 state 版本为 5、2 记忆 + 2 任务、0 冲突，`verify` 通过（状态 `e5d62ebf…`）；随后还原官方 0.1.5、删除设备文件。**限制**：Android 不产生冲突记录；只按 schema 导出；TWPH2 仍是 PBKDF2；不替代 Proof 1。收据 `agent_os/build/proofh-v11-v5-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**状态格式 v5：冲突记录进入 canonical 状态**——`STATE_FORMAT_VERSION=5`，`TaskCheckpoint.conflicts`（空时不写入）；v1–v4 内存迁移（v4 与「仅版本号改为 5」的字节等值校验）；`conflicts`/`status`/`task-list` 均从状态读取，旧 `conflicts.json` 不再读取。演练：A 接受回退冲突后 `task_conflicts:1`；导出到 C 后 C 的同一任务仍带 1 条冲突记录，C 的状态版本为 5，`verify` 通过（状态 `9d46a59e…`）。新增 portable 测试 `version_four_envelopes_migrate_to_version_five`，node 回归测试覆盖冲突随任务迁移（node 54 项、portable 36 项）。state golden 更新为 `fd29eb1f…`。**限制**：只记录步骤回退类冲突；审计链仍只存哈希；旧 `conflicts.json` 被忽略；不替代 Proof 1。收据 `agent_os/build/state-v5-conflicts-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**可读冲突记录**——被接受的步骤回退冲突写入本地 `conflicts.json`（task_id、kind、steps、from_device、signed_at、local/incoming updated_at），新增 `conflicts` 命令，`status` 报告 `conflicts` 计数；审计链仍只存哈希。演练：接受回退后 `task_conflicts:1`，`conflicts` 显示 `regressed_steps [0]`，`status.conflicts=1`，`verify` 通过（状态 `892b70a0…`）。测试 `import_refuses_to_regress_completed_steps` 覆盖（node 测试 54 项）。**限制**：`conflicts.json` 是本地文件、不随状态迁移；只记录步骤回退；不替代 Proof 1。收据 `agent_os/build/conflicts-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**导入步进回退保护与冲突计数**——`merge_incoming` 检测「本地已完成但传入未完成」的步骤：无 `--accept-incoming` 时拒绝（`task … would regress completed steps [0]`），显式接受时应用并返回 `task_conflicts`，审计链记录哈希化冲突事件。演练：A 导出后完成 step 0，B 完成 step 1 后回流；A 导入被拒，接受后 `task_conflicts:1`、任务 `waiting_for_user`、step 0 重新打开、需重新授权，`verify` 通过（状态 `ab53c806…`）。新增测试 `import_refuses_to_regress_completed_steps`（node 测试 54 项）。**限制**：冲突只以哈希写入审计（计数可见、无明文记录）；这是回退保护而非三方合并；只检查已完成步骤；不替代 Proof 1。收据 `agent_os/build/regression-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**导入不覆盖未核对的本地任务**——`merge_incoming` 在替换更新任务前检查本地 `effects_needing_reconciliation`；若无 `--accept-incoming true` 则拒绝并列出待核对 effect。演练：A 崩溃留下 `op-1`，B 核对完成并回流；A 导入时被拒（`task task-1 has unresolved local effects ["op-1"]`），加 `--accept-incoming true` 后任务变为 `completed`，`verify` 通过（状态 `fb0c1787…`）。新增测试 `import_refuses_to_overwrite_unresolved_local_effects`（node 测试 53 项）。**限制**：这是安全门而非三方合并；接受即丢弃本地 checkpoint；只有未核对 effect 会阻止导入；不替代 Proof 1。收据 `agent_os/build/conflict-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**外部审计段去重与本地序号**——`audit-import` 维护 `audit-segments.json`（`seq/fingerprint/head/entries`）；同一 `(fingerprint, head)` 再次导入返回 `already_imported:true` 且不再追加本地记录；首次导入分配 `imported_seq`。演练：首次 `imported_seq=1`、本地审计 1 条；第二次 `already_imported:true`、仍 1 条；索引文件 1 条记录；`verify` 通过（状态 `1bbde087…`）。测试 `audit_import_records_a_foreign_segment` 覆盖去重（node 测试 52 项）。**限制**：以 `(fingerprint, head)` 去重，重签产生新 head 视为新记录；索引是本地文件不在 canonical 状态里；顺序是本地接收顺序；不替代 Proof 1。收据 `agent_os/build/audit-dedup-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**导入并记录外部审计段**——新增 `audit-import`：验证 `TWAS1`（签名 + 链）后，在本地链追加 `audit-segment:<fingerprint>:<head>` 与标记各一条；篡改段被拒。演练：A 导出 1 条记录（head `3a986de3…`，558 B），B 从 0 条审计变为 2 条（head `cf9212e1…`），`verify` 通过（状态 `8e740f60…`）。新增测试 `audit_import_records_a_foreign_segment`（node 测试 52 项）。**限制**：本地只记录对端指纹与链头，不合并对端条目；重复导入会重复记录；这是“已收到”的证据而非全局顺序；不替代 Proof 1。收据 `agent_os/build/audit-import-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**节点摘要命令 + `updated_at` 修复**——新增 `status`（设备/状态版本/记忆/tombstone/任务/策略/grant/审计头/能力数）与 `task-list`（id、goal、status、open steps、needs_authorization、updated_at）；修复 `add-task`/`plan-task` 未写 `checkpoint.updated_at` 的问题（影响双向合并排序）。演练：status 显示 v4、1 记忆、1 tombstone、2 任务、5 审计、8 能力；task-list 的 `updated_at` 为 1794655020000/1794655021000；`verify` 通过（状态 `554eed3c…`）。新增测试 `task_list_and_status_summarize_state`（node 测试 51 项）。**限制**：摘要不排序/分页；能力数来自编译期注册表；不替代 Proof 1。收据 `agent_os/build/status-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**可共享的签名审计段（TWAS1）**——新增 `audit-export`（把本地链导出为 `TWAS1`：magic + SPKI + JSON + DER 签名，签名覆盖 `traceweave-audit-segment-v1`+JSON）与 `audit-verify`（验签 + 重建链并校验链接）。演练：A 导出 2 条记录（head `739f5378…`，805 B），B 独立验证 `chain_verified:true` 且识别 device id；篡改签名被拒（`audit segment signature does not verify`）；`verify` 通过（状态 `1fa2d774…`）。新增测试 `audit_segment_is_signed_and_verifiable`（node 测试 50 项）。**限制**：审计段是独立证据文件，不并入本地链；payload 仍只哈希；不证明墙钟顺序；不替代 Proof 1。收据 `agent_os/build/audit-segment-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**审计链可查看**——新增 `audit --dir [--limit N]`：列出最近的 `seq/hash/prev_hash/payload_hash`、链头与 `verified`，并说明 payload 只哈希不存储。演练：add+delete 两条记录，head `739f5378…`，`verified:true`，`verify` 通过（状态 `5d6ec8fa…`）。新增测试 `audit_command_shows_the_hash_chain`（node 测试 49 项）。**限制**：审计链是本地的（导入只追加一条本地记录，不复制对端链）；payload 不可读；不替代 Proof 1。收据 `agent_os/build/audit-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**导入前预览**——新增 `preview-import`：解密封套、解析状态，报告将新增/更新/删除的记忆、将新增/更新的任务、不会导入的 grant 数，**不修改本地状态**。演练：空 B 预览显示 `memories_new:[mem-1]`、`memories_tombstoned:[mem-2]`、`tasks_new:[task-1]`，B 仍为空；导入后再次预览无新增；`verify` 通过（状态 `75c0c961…`）。新增测试 `preview_import_is_read_only_and_reports_changes`（node 测试 48 项）。**限制**：已存在的记忆一律列为 updated；需要先提供口令；只报告 id/计数；不替代 Proof 1。收据 `agent_os/build/preview-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**双向任务连续性**——`merge_incoming` 对已存在的任务也按 `updated_at` 采用更新版本（仍强制重新授权），因此在一台节点核对完成的任务可以回流到原节点。演练：A 写 `note.md` 后崩溃（effect 未记录）→ 导出到 B → B 看到 `effects_needing_reconciliation: [op-1]` → B 核对 succeeded 并完成步骤 → 导出回 A → A 的同一任务变为 `completed`、无待核对 effect、效果文件仍只有一份，`verify` 通过（状态 `3cc33a03…`）。新增测试 `reconciled_task_flows_back_to_the_originating_node`（node 测试 47 项）。**限制**：任务是 last-updated-wins，不做字段级并发合并；导入仍强制重新授权；效果本身不迁移；不替代 Proof 1。收据 `agent_os/build/two-way-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**删除意图作为 tombstone 跨节点迁移**——新增 `delete-memory`（写 `value=None` 的 tombstone，actor 下一时钟）；tombstone 随状态导出/导入，之后的本地或远端写入都不能复活（`merged: Tombstoned`）。演练：A 删除后 memories 0 / tombstones 1，A 再写仍 Tombstoned；导出到 B 后 B memories 0 / tombstones 1，B 再写仍 Tombstoned，`verify` 通过（状态 `ca6ad6cf…`）。新增测试 `memory_deletion_travels_as_a_tombstone`（node 测试 46 项）。**限制**：只有删除、无 undelete；并发写由向量时钟规则决定；Android 尚无删除命令；不替代 Proof 1。收据 `agent_os/build/tombstone-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**一条命令复现连续性实验**——新增 `agent_os/scripts/portable_continuity_demo.sh`：合成 Android 风格状态（2 记忆 + 1 任务、步骤 payload）→ Argon2id handoff → 第二节点继续（真实本地模型）→ 撤销源设备 → 拒绝其后续记录 → `verify`。演练结果：handoff 3585 B、导入 2 记忆/1 任务/0 grant、继续 2/2 步 `completed`、撤销后拒绝（`untrusted device for signed-at 1800`）、状态 `1da2908e…`。portable-core CI 增加同一脚本步骤（无 Ollama 时 synthesis 走确定性回退）。**限制**：使用合成 Android scope，不读取真机；时间戳固定；不替代 Proof 1。收据 `agent_os/build/continuity-demo-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**模型允许列表策略**——`policy-set --name allow_model.<model>` 形成模型白名单（存在任一 allow_model 时生效）；synthesis 在选择模型后检查白名单，strict 下拒绝并让步骤失败，非 strict 下记录 `synthesis:model-not-allowed`。演练：允许 `qwen2.5:1.5b`、禁止 3b（即使 3b 有 grant）→ 3b 任务被拒（`model is not in the allowlist: qwen2.5:3b`），1.5b 任务 `completed`，`verify` 通过（状态 `558117bf…`）。新增测试 `model_allowlist_blocks_other_models`（node 测试 45 项）。**限制**：白名单用布尔策略编码；无通配符/按提供商；不替代 Proof 1。收据 `agent_os/build/model-allowlist-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v10：Android 导出 v4**——Track B 生产/验证导出器改为 `version:4`；真机应用内 sealed 导出（1564 B，state sha256 `f39779c1…`，生产指纹 `544a9e2e…`），Mac `import-sealed` 后 state 版本为 4、2 个任务带中文 payload，`verify` 通过（状态 `b9d3ac75…`）；随后还原官方 0.1.5、删除设备文件。**限制**：Android 暂不输出 policies（空映射）；TWPH2 仍是 PBKDF2；payload 是计划提示词；不替代 Proof 1。收据 `agent_os/build/proofh-v10-v4-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**状态格式 v4：策略随个人状态迁移**——`STATE_FORMAT_VERSION=4`，`SubstrateState.policies`（空时不写入）；v1/v2/v3 内存迁移（v3 与「仅版本号改为 4」的字节等值校验）；新增 `policy-set`/`policy-show`（`require_signed_adapters`、`strict_synthesis`）；导入以 **true-wins** 合并策略，不放松本地要求。演练：A 设 `strict_synthesis=true` → A 的 run-plan 拒绝缺模型授权的 synthesis；Argon2 导出到 B 后 B 也是 v4 且策略为 true，同样拒绝；`verify` 通过（状态 `ad20cd23…`）。state golden 更新为 `c7f30ce1…`。新增测试 `policies_migrate_with_the_state`（node 44 项、portable 35 项）。**限制**：只有两个策略键；true-wins 意味着接收方不能放松对端要求；本地 marker 仍并存；不替代 Proof 1。收据 `agent_os/build/state-v4-policy-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**`demo.note.read` 读取真实便笺**——新增 `add-note`（写 `D/notes/<name>`，拒绝路径分隔符）；`demo.note.read` 在 scope 指向存在的便笺时读取文件并记录文件摘要，否则回退到步骤 payload。演练：`welcome.txt`（10 B，sha256 `f14258e4…`）被读取，证据与文件摘要一致；缺失便笺回退 `note-payload:`；任务 `completed`，`verify` 通过（状态 `c30d2cb7…`）。新增测试 `demo_note_read_uses_a_real_note_or_the_payload`（node 测试 43 项）。**限制**：Android 的 `synthetic.welcome` 没有本地便笺，仍用 payload 回退；便笺是节点目录下的明文文件；不替代 Proof 1。收据 `agent_os/build/pc3-note-read-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**节点级严格合成策略**——新增 `require-strict-synthesis --dir D [--on false]`（写/删 `.strict-synthesis`）；marker 存在时 `run-plan` 不需要 `--strict` 也拒绝缺少模型 grant 的 synthesis。演练：marker 开启 → 跳过（`builtin.synthesis requires an engine.run model grant`）、任务 `waiting_for_user`、effect 可重试；关闭后重试 → `completed`，`verify` 通过（状态 `8c5aeca9…`）。新增测试 `node_strict_synthesis_marker_applies_without_flags`（node 测试 42 项）。**限制**：marker 是本地文件；失败 attempt 可重试；`demo.note.read` 仍是 shim；不替代 Proof 1。收据 `agent_os/build/pc3-strict-policy-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**严格合成模式**——`run-plan --strict true` 下，`builtin.synthesis` 缺少 `engine.run` 模型 grant 时不再降级，而是让步骤失败（effect 可重试、任务 `waiting_for_user`）；有 grant 时正常调用模型。演练：strict 无 grant → 跳过原因 `builtin.synthesis requires an engine.run model grant`；授权后 → `ollama:qwen2.5:1.5b:Hello! How can I assist you today?`、任务 `completed`，`verify` 通过（状态 `16607476…`）。新增测试 `strict_synthesis_fails_without_a_model_grant`（node 测试 41 项）。**限制**：严格模式只作用于单次 run-plan，不是节点级策略；失败会留下可重试 effect；`demo.note.read` 仍是 shim；不替代 Proof 1。收据 `agent_os/build/pc3-strict-synthesis-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**步骤 scope 选择合成模型**——`builtin.synthesis` 的 scope 为 `ollama:<model>` 时使用该模型，否则用 `TRACEWEAVE_SYNTHESIS_MODEL`；`engine.run` grant 必须与所选模型一致。演练：步骤 scope `ollama:qwen2.5:3b`、同时授权 `builtin.synthesis` 与 `engine.run ollama:qwen2.5:3b` 后，证据为 `ollama:qwen2.5:3b:Hello`，任务 `completed`，`verify` 通过（状态 `4fd6802b…`）。新增测试 `synthesis_model_comes_from_the_step_scope`（node 测试 40 项）。**限制**：只识别 `ollama:` 前缀；缺 grant 仍降级而非失败；`demo.note.read` 仍是 shim；不替代 Proof 1。收据 `agent_os/build/pc3-scope-model-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**合成模型调用需要按任务的模型 grant**——`builtin.synthesis` 在调用 Ollama 前检查 `authorize(engine.run, ollama:<model>)`；没有 grant 时记录 `synthesis:model-grant-missing:<payload>` 且不调用模型，步骤仍完成。演练：无 grant 的 v9 任务得到 fallback 证据；新任务同时授权 `builtin.synthesis` 与 `engine.run ollama:qwen2.5:1.5b` 后得到 `ollama:qwen2.5:1.5b:Success.`，`verify` 通过（状态 `fccf4457…`）。新增测试 `synthesis_without_model_grant_does_not_call_the_model`，并更新 `builtin_synthesis_uses_ollama_when_available` 以同时授予模型权限（node 测试 39 项）。**限制**：模型 id 仍来自环境变量而非步骤 scope；无 grant 时静默降级而非失败；`demo.note.read` 仍是 shim；不替代 Proof 1。收据 `agent_os/build/pc3-model-grant-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Android 步骤在 Mac 上用真实本地模型合成**——`builtin.synthesis` 优先调用 Ollama（`TRACEWEAVE_SYNTHESIS_MODEL`，默认 `qwen2.5:1.5b`），证据记录 `ollama:<model>:<answer>`，Ollama 不可用时退回确定性记录；`demo.note.read` 仍是延续 shim。演练：v9 的两个 Android 任务各 2/2 步执行、均 `completed`，`verify` 通过（状态 `5179d97f…`）。新增测试 `builtin_synthesis_uses_ollama_when_available`（Ollama 缺席时跳过；node 测试 38 项）。**限制**：只有 synthesis 调用模型；模型选择走环境变量而非按任务 grant；不评估输出质量；不替代 Proof 1。收据 `agent_os/build/pc3-synthesis-model-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**撤销后端到端 + 修复 sealed/signed 导入缺口**——用 v9 Android 状态先在 Mac 上把两个任务跑完，再撤销 `android-production`（enrollment 之后、handoff 的 `signed_at` 之前）：同一份 sealed handoff 再导入被拒（`handoff device is revoked at …`），本地记忆/任务仍可继续，`verify` 通过（状态 `077935d2…`）。**发现并修复真实缺口**：`import-signed`/`import-sealed` 原先只检查 enrollment，不检查 revoked；现在要求 `Trust::Active`，或 `Trust::Revoked` 且 `signed_at < revoked_at`（撤销前的历史数据仍接受）；新增回归测试 `revoked_device_cannot_send_sealed_handoffs`，并更新 `signed_handoff_respects_revocation_time`（node 测试 37 项）。**限制**：撤销是本地的——导出到新节点不会复制撤销记录（每个节点各自维护身份册，符合「历史可迁移、权限不自动继承」）；被撤销设备仍可作为全新身份重新申请信任；Android 仍 PBKDF2；不替代 Proof 1。收据 `agent_os/build/pc2-revoke-e2e-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Android 任务在 Mac 上继续完成**——新增节点侧 `demo.note.read` / `builtin.synthesis` 适配器（消费步骤 payload，记录摘要证据），用 Proof H v9 的真实 Android 状态（2 个任务、中文 payload）演练：每任务 2 步全部执行、无跳过，两个任务均 `completed`、`verify` 通过（状态 `414df19d…`）；先用错误 scope 尝试被 `ScopeMismatch` 拒绝，证明 scope 强制生效。新增测试 `android_demo_steps_continue_on_the_node`（node 测试 36 项）。**限制**：节点适配器是延续 shim，不重现 Android 本地模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-android-continue-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**强制签名适配器 manifest**——新增 `require-signed-adapters --dir D [--on false]`（写/删 `.require-signed-adapters`）；marker 存在时 `load_adapters` 拒绝未签名 manifest。演练：开启强制后未签名 `capabilities` 报 `this node requires a signed adapters.json (run sign-adapters)`；`sign-adapters` 后（84 B / 70 B 签名）列出 `signed:true`；关闭并删除签名后恢复未签名可用。新增测试 `require_signed_adapters_refuses_unsigned_manifests`（node 测试 35 项）。**限制**：marker 是本地文件，能写节点目录的人可关闭；签名仍只覆盖 adapters.json；不替代 Proof 1。收据 `agent_os/build/adapter-require-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**适配器 manifest 签名**——新增 `sign-adapters`：用个人身份根对 `adapters.json` 签 DER ECDSA，写 `adapters.sig`；`load_adapters` 在读取时用 `state.bin` 里当前 root 验签，不匹配即拒绝整个 manifest。演练：未签名为 `signed:false`，签名后 `signed:true`（84 B manifest / 70 B 签名），修改 manifest 后 `capabilities` 报 `adapters.sig does not verify against the identity root`；另一身份的签名同样被拒（自动化）。新增测试 `signed_adapter_manifest_is_tamper_evident`（node 测试 34 项）。**限制**：未签名 manifest 仍被接受（标记 signed:false）；签名只覆盖 adapters.json，不覆盖命令文件（需 per-adapter sha256）；无沙箱；不替代 Proof 1。收据 `agent_os/build/adapter-signed-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**适配器输出流式截断**——`run_adapter` 改为 reader 线程边读边截断（stdout/stderr 都排空，stdout 最多 `max_output_bytes`），截断时在证据前加 `(truncated)`；修复了「先等进程退出再读管道」可能被大输出阻塞的问题。演练：100 KB 输出（`yes | head -c 100000`）在 28 ms 内完成，cap=1000，任务 `completed`、证据带 truncation 标记，`verify` 通过（状态 `b2ae8f3c…`）。新增测试 `external_adapter_truncates_large_output_without_blocking`（node 测试 33 项）。**限制**：子进程不退出时仍要等 timeout；只保存 stdout；无沙箱；不替代 Proof 1。收据 `agent_os/build/adapter-stream-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**外部适配器加固：超时、输出上限、SHA-256 pin**——`adapters.json` 支持 `timeout_ms`（默认 5000）、`max_output_bytes`（默认 65536）与可选 `sha256`（命令文件校验，不匹配则拒绝整个适配器列表）；`capabilities` 输出超时与是否 pin。演练：`slow.echo`（`sleep 5`，timeout 100ms）在 `run-plan` 中被跳过（`timed out after 100 ms`），任务 `waiting_for_user`、步骤仍 open、effect 可重试；错误 `sha256` 使 `capabilities` 直接报错（`checksum does not match`）。新增测试 `external_adapter_timeout_and_checksum_are_enforced`（node 测试 32 项）。**限制**：输出在进程退出后才截断（子进程写满管道仍可能阻塞）；checksum 只覆盖命令字节，不覆盖依赖或 manifest；无沙箱；不替代 Proof 1。收据 `agent_os/build/adapter-limits-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**外部能力适配器（adapters.json）**——节点目录可声明外部适配器 `{id, command, args, scopes}`：`capabilities` 以 `external:true` 列出（命令存在即可用），`run-plan` 以 `{{content}}`/`{{scope}}` 替换后执行，并把 stdout 记为证据。演练：`custom.echo` → `/bin/echo custom:{{content}}`，`run-plan --content "hello adapter"` 执行成功，证据 `plan:text:622729…:custom:hello adapter`，任务 `completed`、`verify` 通过（状态 `6c8dfc7b…`）。新增测试 `external_adapter_runs_through_run_plan`（node 测试 31 项）。**限制**：adapters.json 可以执行任意绝对路径命令（无签名/白名单/沙箱/超时/资源限制），只是研究扩展点；不替代 Proof 1。收据 `agent_os/build/adapters-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v9：Android 导出 v3（带步骤 payload）**——Track B 生产导出器与验证包导出器改为写 canonical `version:3`，并把 `ExecutionPlan.Step.prompt` 作为 `payload` 写入步骤；真机经应用内口令 sealed 导出（1563 B，state sha256 `2eec9a32…`，生产指纹 `544a9e2e…`），Mac `import-sealed` 后 state 版本为 3、2 个任务均带中文步骤 prompt payload，`verify` 通过（状态 `13f18630…`）；随后还原官方 0.1.5、删除设备文件。新增 portable 测试 `version_three_exporter_payload_is_canonical`（portable 35 项、node 30 项）。**限制**：payload 是计划提示词而非执行输入；Mac 尚不执行 Android 的 demo/builtin 能力；Android 的 TWPH2 仍是 PBKDF2；验证包导出器本轮未再上真机；不替代 Proof 1。收据 `agent_os/build/proofh-v9-v3-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**状态格式 v3：步骤 payload 持久化并跨设备迁移**——`STATE_FORMAT_VERSION=3`，`CheckpointStep.payload` 可选（为 None 时不写入 canonical）；v1/v2 在内存中迁移（v2 必须与「仅版本号改为 3」的字节完全一致，否则拒绝），canonical-only 读取要求 v3；`import-signed`/`import-sealed` 改用 `from_bytes`，因此仍接收 Android 的 v2 handoff。新增 `set-payload`；`run-plan` 无 `--content-<index>` 时使用 checkpoint 里的 payload，并在执行后持久化。演练：A 存 `payload from A`（state 版本 3）→ Argon2 导出 → B 导入 → `run-plan` 无 content 写出 `payload from A`、任务 `completed`，`verify` 通过（状态 `81168805…`）。新增测试 `version_two_envelopes_migrate_and_version_three_is_required_canonical`、`step_payload_travels_with_the_checkpoint`（node 30 项、portable 34 项）。state golden 摘要更新为 `2cbdeea0…`。**限制**：payload 是不透明字符串；Android 导出仍是 v2（导入迁移但不带 payload）；v2 迁移是版本号等值校验而非通用转码；不替代 Proof 1。收据 `agent_os/build/state-v3-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**run-plan 按步骤 payload**——`run-plan --content-<index>` 覆盖共享 `--content`，每个步骤可用不同内容；演练：两步文件任务分别写入 `first payload`/`second payload`（sha256 `bdaddc71…`/`969e6ff8…`），两步均执行、任务 `completed`、`verify` 通过（状态 `a9e62de5…`）。新增测试 `run_plan_uses_per_step_payloads`（node 测试 29 项）。**限制**：payload 是 CLI 参数而非 checkpoint 数据，跨设备恢复无法从任务本身重建 payload；持久化需要改变 canonical 格式；不替代 Proof 1。收据 `agent_os/build/pc3-payload-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**执行模型生成的计划（run-plan）**——新增 `run-plan`：逐步检查能力注册表与 grant，执行 `file.write`/`clipboard.write`/`reminders.create`/`calendar.create`/`engine.run`（native/ollama），其余（http.post、越权、无效 scope）以**明确原因跳过**；`plan-task` 对 file.write 的 scope 做文件名归一化。演练：`qwen2.5:1.5b` 为 `summarize a note` 生成 6 步计划，实际执行 4 步（日历、提醒、剪贴板、文件），跳过 http.post（不支持）与 engine.run（NoGrant）；任务保持 `active`、open steps 为跳过的两步，`verify` 通过（状态 `c83792de…`）；临时提醒/日历/剪贴板已清理。新增测试 `run_plan_executes_file_steps_and_reports_skips`（node 测试 28 项）。**限制**：run-plan 不执行 http.post；engine.run 需有效 scope 与 grant；所有步骤共用同一个 `--content`；不替代 Proof 1。收据 `agent_os/build/pc3-run-plan2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**版本化状态封套：Argon2id（TWPN2）**——node `export --kdf argon2` 生成 `TWPN2`（magic + salt/nonce + 密文；密钥 = Argon2id m=19456KiB, t=2, p=1，32 字节；AES-256-GCM，AAD=头部），`import` 按 magic 自动识别 TWPN1（PBKDF2）或 TWPN2。演练：Argon2id 导出（1526 B，magic `TWPN2`，plaintext sha256 `f0760b6a…`）→ B 导入 1 条记忆、`verify` 通过（状态 `ba3a348c…`）；错误口令被拒；篡改密文由自动化测试覆盖。新增测试 `argon2_envelope_roundtrips_and_rejects_tampering`（node 测试 27 项）。**限制**：Argon2 仅用于 node 状态封套；Android `TWPH2` 仍 PBKDF2；KDF 参数固定在版本里；不替代 Proof 1。收据 `agent_os/build/argon2-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-3 模型生成计划：两个本地 LLM 为同一目标产出不同步骤**——新增 `plan-task`：提示中列出本机可用能力，要求模型返回 JSON 步骤数组（1–12 步），校验后写成任务 checkpoint。演练：`qwen2.5:1.5b` 与 `qwen2.5:3b` 对同一 goal（`plan a note workflow`）分别产出 8 步计划（plan sha256 分别为 `b844c941…`、`578b4523…`），任务身份/证据槽/授权规则保持一致，均以 `waiting_for_user`、`needs_authorization=true` 开始；跨模型使用计划授权被 `ScopeMismatch` 拒绝；`verify` 通过（状态 `08996088…`）。顺带修复 Ollama 分块响应解码。新增自动化测试 `ollama_plan_keeps_task_identity_across_models`（Ollama 不在时跳过；node 测试 26 项）。**限制**：计划只是提案，执行仍需授权与能力可用；不评估计划质量；仅本机 Ollama；不替代 Proof 1。收据 `agent_os/build/pc3-llm-plan-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 真实模型替换：两个本地 LLM 跑同一目标**——`engine-run --engine ollama --model` 调用本机 Ollama（`qwen2.5:1.5b` 与 `qwen2.5:3b`），能力 scope 为 `ollama:<model>`，证据记录响应前缀 + SHA-256。演练：两个同 goal（`greet the user`）的任务分别由 1.5b（响应 `Hello.`）与 3b（响应 `Hi.`）完成，任务身份/目标保持不变，二者状态均为 `completed`；用 1.5b 的 grant 去跑 3b 被 `ScopeMismatch` 拒绝；`verify` 通过（状态 `88b51887…`）。新增自动化测试 `ollama_engine_swaps_models_without_changing_task_identity`（Ollama 不在时跳过；node 测试 25 项）。**限制**：仅本机 Ollama、固定短提示、不评估输出质量；证据只存响应前缀+摘要；不替代 Proof 1。收据 `agent_os/build/pc3-llm2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 应用级能力：macOS 日历事件 + 表驱动能力注册表**——新增 `calendar-effect`（`osascript` 创建日历事件，能力 `calendar.create`/scope `calendar`），并把 `capabilities` 改为从 `CapabilitySpec` 表生成；所有 effect 命令先查表，再记录 attempt。演练：A 创建事件后崩溃（事件数 1）；B 未核对/已核对的重试分别被 `NeedsReconciliation`、`AlreadyPerformed` 拒，**事件数始终为 1**；完成步骤后任务 `completed`，`verify` 通过（状态 `4e2ba19f…`）；演示事件已删除。新增 macOS-only 自动化测试 `calendar_effect_is_created_once_across_nodes`（node 测试 24 项）。**限制**：仅 calendar 1、固定 1 小时事件、无时区选择；会临时写入用户日历（已清理）；无模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-calendar-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 应用级能力：macOS 提醒事项恰好创建一次**——node 新增 `reminder-effect`（`osascript` 调用 Reminders，能力 `reminders.create`/scope `reminders`），先过 policy、先持久化 attempt，再创建提醒。演练：A 创建提醒后崩溃（提醒数 1）；任务移到 B 后，未核对的重试被 `NeedsReconciliation` 拒、核对后的重试被 `AlreadyPerformed` 拒，**提醒数始终为 1**；完成步骤后任务 `completed`，`verify` 通过（状态 `de4e8b9e…`）；演示提醒已删除。新增 macOS-only 自动化测试 `reminder_effect_is_created_once_across_nodes`（node 测试 23 项）。**限制**：仅 macOS Reminders；演练会临时写入用户提醒数据库（已清理）；无模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-reminders-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 真实 OS 能力：macOS 剪贴板写入恰好一次**——node 新增 `clipboard-effect`（`pbcopy`，能力 `clipboard.write`/scope `clipboard`，不属于文件系统）。演练：A 写入剪贴板后崩溃（剪贴板为写入内容）；任务移到 B 后视图 `effects_needing_reconciliation=["copy"]`；B 先把剪贴板设为哨兵，未核对的重试被 `NeedsReconciliation` 拒、核对后的重试被 `AlreadyPerformed` 拒，两次后剪贴板仍是哨兵（**没有第二次写入**）；完成步骤后任务 `completed`、`needs_authorization=false`，`verify` 通过（状态 `65f4f429…`）。新增 macOS-only 自动化测试 `clipboard_effect_is_written_once_across_nodes`（结束后恢复原剪贴板；node 测试 22 项）。**限制**：仅 macOS pbcopy；剪贴板是用户会话全局状态；无模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-clipboard-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**能力可替换：缺失适配器被拒而不是绕过**——node 新增 `capabilities`（列出本机真实适配器 `file.write`、`http.post`、`engine.run` 及拒绝示例），`effect-execute` 在记录 attempt 之前拒绝非 `file.write` 能力。演练：任务步骤要求 `calendar.write`、grant 已授权，但执行被拒（`unsupported capability on this device`），**没有创建 effects 目录**、任务视图无待核对项、`verify` 通过（状态 `e943fa61…`）。新增自动化测试 `unsupported_capability_is_refused_before_any_effect`（node 测试 21 项）。**限制**：适配器是编译期固定列表，没有动态插件注册；授权与可用性是两道独立检查；不替代 Proof 1。收据 `agent_os/build/pc3-capability-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 任务状态派生**——`TaskCheckpoint::refresh_status` 现在从步骤/副作用状态派生任务状态：全部步骤完成且副作用已解决 → `completed`（清除 `needs_authorization`）；存在 unknown/failed 副作用或需重新授权 → `waiting_for_user`；有未完成步骤且已授权 → `active`。`authorize` 清除 `needs_authorization`，导入任务强制重新授权。演练（两步任务）：授权后 `active`；副作用 in-flight 仍 `active`（恢复视图已列出待核对项）；结果 unknown → `waiting_for_user`；导入后 `waiting_for_user` 且 `needs_authorization=true`；重新授权后仍 `waiting_for_user`（未知副作用未解决）；核对并完成两步 → `completed`、无 open steps、`needs_authorization=false`，`verify` 通过（状态 `a9f18251…`）。state golden 摘要更新为 `ccc7c0b3…`；新增 portable 测试 `task_status_follows_steps_and_effects`（portable 33 项、node 20 项）。**限制**：崩溃留下的 in-flight 副作用在记录为 unknown/核对前仍显示 `active`（恢复视图已提示核对）；无模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-status2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v8：口令在应用内输入**——Track B 导出器改为「EditText 口令 + Export sealed handoff」按钮，不再依赖 adb intent extra；真机输入 18 字符口令后导出 sealed `TWPH2`（1351 B，state sha256 `f135bc52…`，生产指纹 `544a9e2e…`，2 记忆 + 2 任务），Mac 用同一口令 `import-sealed` 成功、任务 `open_steps=[0,1]`、`verify` 通过（状态 `34d593ff…`）；随后还原官方 0.1.5、删除设备文件。**限制**：仍是开发构建里的普通口令框（无 keychain 支撑/限速）；KDF 仍 PBKDF2 60 万轮；任务保留在应用数据库；导出器只在本地分支。收据 `agent_os/build/proofh-v8-ui-pass-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**PC-3 网络能力：loopback HTTP 副作用恰好一次**——node 新增 `http-effect`（仅允许 `127.0.0.1/localhost` 的 HTTP POST，先过 policy、先持久化 attempt、发送后记录审计；`--crash-after-send true` 模拟发送后崩溃）。演练：A 向本地 fixture `127.0.0.1:8765` 发送一次 `POST /inbox` 后崩溃，fixture 记录 **1** 次请求；任务移到 B 后视图显示 `notify` 待核对；B 未核对/已核对的重试分别被 `NeedsReconciliation`、`AlreadyPerformed` 拒绝，fixture 始终只有 **1** 次请求；完成步骤后 `verify` 通过（状态 `a034a6ef…`）。新增自动化测试 `http_effect_is_sent_once_across_nodes`（node 测试 20 项）。**限制**：只支持 loopback HTTP、无 TLS/外网；fixture 是本地测试服务器；无模型推理；不替代 Proof 1。收据 `agent_os/build/pc3-http-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 端到端（两步版）：`--steps` 多步骤任务 + 两个真实文件副作用**——node `add-task` 支持 `--steps "capability:scope,..."`，使任务可带多个待办步骤。演练：A 创建两步任务（`report.md`、`summary.md`），执行第一步真实写入（sha256 `0c7e7f04…`）后模拟崩溃；B 导入后视图 `open_steps=[0,1]` 且 `write-report` 待核对；B 未核对/已核对的重试分别被 `NeedsReconciliation`、`AlreadyPerformed` 拒绝且**不写文件**；B 完成 step 0、授权新 scope、真实写入 `summary.md`（sha256 `761b7ad8…`）、完成 step 1，最终视图无 open steps/待核对项，`verify` 通过（状态 `84817c35…`）。自动化测试同步为两步断言（node 测试 19 项）。**限制**：两步都是文件写；无模型推理；任务状态仍为 queued；不替代 Proof 1。收据 `agent_os/build/pc3-e2e2-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**PC-3 端到端：一个任务、两个节点、真实文件副作用恰好一次**——A 上任务执行真实 `file.write`（`report.md`，sha256 `0c7e7f04…`）后模拟崩溃；导出的 checkpoint 在 B 上显示 `open_steps=[0]` 与 `effects_needing_reconciliation=["write-report"]`；B 未核对前的重试被 `NeedsReconciliation` 拒、核对后的重试被 `AlreadyPerformed` 拒，两次都**没有写文件**；B 完成 step 0、重新授权新 scope 后写入 `summary.md`（sha256 `761b7ad8…`），最终视图无 open steps/待核对项，`verify` 通过（状态 `1ac21ba8…`）。新增自动化测试 `task_with_real_effect_resumes_across_nodes_without_replay`（node 测试 19 项）。**限制**：任务是单步骤（`add-task` 只建一步），第二次写入是额外 effect 而非第二步；副作用是本地文件写；无模型推理；任务状态仍为 queued（只有步骤/副作用状态推进）；不替代 Proof 1。收据 `agent_os/build/pc3-e2e-20261114/receipt.json`（本地），记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)。
- 2026-11-14：**Proof H v7：生产 UI 真实任务 + 生产密钥 + 加密 handoff 跨 OS 恢复**——在 Track B 构建里用生产 UI 创建两个真实任务（`trip checklist`，每个两个 pending 步骤：`demo.note.read`、`builtin.synthesis`），关键发现：本地规划需要 `libtraceweave_local_model.so` 运行库，缺少时 review 页无法本地规划；补齐 native lib 后任务真正落库。用生产 Keystore 设备密钥（指纹 `544a9e2e…`）导出 sealed `TWPH2`（1351 B，state sha256 `f135bc52…`），Mac `import-sealed` 合入 2 条记忆 + **2 个任务**；恢复视图 `open_steps=[0,1]`、`needs_authorization=true`，在 Mac 完成 step 0 后变为 `open_steps=[1]`，`verify` 通过（状态 `85e65934…`）。随后还原官方 0.1.5 APK（导出器消失），两个任务保留在应用数据库中。**限制**：任务是在 Track B 开发构建里创建的（同库同包）；本地规则规划未执行模型推理；口令经 adb extra；能力是 demo/builtin 占位，未触发真实外部副作用；导出器仅在本地分支。收据 `agent_os/build/proofh-v7-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**Proof H v6：任务检查点跨 OS 恢复（验证包真实任务对象）**——设备解锁后，给验证包 `SignedHandoffActivity` 增加 `SEED_TASK_AND_SIGN`：用 `AgentStore.createTask` + `savePlan` 创建带两个 pending 文档步骤的任务，`exportData()` 读回并签 `TWPH1`（727 B，state sha256 `0a10c831…`，设备指纹 `a4bd377f…`）。Mac `import-signed` 合入任务，恢复视图 `open_steps=[0,1]`、`needs_authorization=true`；在 Mac 上 `complete-step 0` 后视图变为 `open_steps=[1]`，`verify` 通过（状态 `78f68421…`）。**诚实范围**：任务是验证包数据库里的合成测试数据，签名者是验证包设备密钥；生产 UI 三次尝试均未创建任务（智能体规划需要未安装的模型、日程草稿未落库、文档流程未建任务），没有伪造生产任务。收据 `agent_os/build/proofh-v6-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。设备上的 handoff 已删除，0.1.5 生产应用未改动。
- 2026-11-14：**任务步骤进入 portable handoff（主机侧验证；真机被锁阻断）**——Track B 导出器（本地分支 commit `b041b68`）把真实任务的 plan 步骤写进 canonical v2：`index/capability/scope/status/evidence`（observation 作为证据），状态映射为 `awaiting_approval/pending/ready/completed/failed/skipped`。主机侧新增两个测试：`android_task_step_export_is_canonical_and_resumable`（portable：导出器字面 JSON 是 canonical，恢复视图 `open_steps=[0]`）与 `sealed_handoff_carries_resumable_task_steps`（node：带任务的 sealed handoff 导入后 `task` 显示未完成步骤且需重新授权）。node 测试 **18 项**、portable **32 项**。**真机演练被阻断**：Pixel 6a 当前被数字 PIN 锁屏，无法安装/运行 Track B 导出器，因此没有 v6 收据；手机数据未改动，官方 0.1.5 仍在。下一步需要解锁设备（或提供 PIN）后执行真实任务导出。
- 2026-11-14：**Proof H v5：加密 + 生产设备密钥签名的 handoff**——Track B 分支给导出器加 sealed 模式：canonical 状态先由生产 Keystore 设备密钥签名，再用档案同款 PBKDF2-HMAC-SHA256（60 万轮）+ AES-256-GCM 加密，AAD 为 `TWPH2` 头（含签名），格式 `TWPH2 | signed_at | SPKI | sig | salt | nonce | ct`。真机导出 2 条真实记忆、498 B（sha256 `3cc2a0fc…`），文件内**无可读记忆明文**；Mac 新增 `import-sealed`：解密、按 SPKI 解析设备、验签后合入 2 条记忆、`verify` 通过（状态 `1c665240…`）；错误口令与篡改密文均被拒（`wrong passphrase or corrupted sealed handoff`），篡改头部签名由 AAD 在解密阶段拦下。随后还原官方 0.1.5 APK、删除设备上的 handoff 文件。node 测试 **17 项**。**限制**：Track B 开发构建（同版本号 + 额外活动）；口令经 adb intent extra 传入；KDF 仍是 PBKDF2 60 万轮（未用 Argon2）；任务步骤细节仍未导出；导出器只在本地分支。收据 `agent_os/build/proofh-v5-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**Proof H v4：生产应用设备密钥签名真实数据**——在本地 Track B 分支 `trackb/production-export`（commit `f6dd457`，未推送）给生产应用加只读导出器：`AgentStore.exportData()` 抽出档案采集逻辑，`PortableExportActivity` 读真实数据库、构建 canonical v2、用**生产应用 Keystore 设备密钥**（alias `com.inceptless.traceweave.device-identity.v1`）签 `TWPH1` 并写入 Downloads；包名/versionCode/签名与 0.1.5 相同、无 schema/线协议改动。真机执行：导出 2 条真实记忆（450 B，state sha256 `55d7f442…`，设备指纹 `544a9e2e…`），Mac `import-signed` 按 SPKI 解析并合入 2 条记忆、`verify` 通过（状态 `08edd5de…`）；篡改签名被拒。随后用官方 0.1.5 APK `install -r` 还原：版本 0.1.5、导出器活动消失、应用可打开、数据保留。**限制**：该构建是仅用于这次演练的开发构建（同版本号 + 额外活动），不是发布物；签名者是应用设备身份而非个人身份根；handoff 是明文（已签名未加密）；任务步骤细节仍未导出；导出器代码只在本地分支。收据 `agent_os/build/proofh-v4-20261114/receipt.json`（本地），记录更新 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-14：**Linux Secret Service 真实验证**——在 Docker（`rust:1.94-slim`，x86_64 Linux）里安装 `libsecret-tools`、`gnome-keyring`、`dbus-x11`，用 `dbus-run-session` 解锁 keyring，`secret-tool` 的 store/lookup 探针返回正确值；随后跑完整套件：**node 16 项、portable 31 项全部通过**（macOS 专用的 Keychain/key-agent 测试在 Linux 按设计跳过）。新增 Linux 专用测试 `real_secret_service_roundtrip_when_available`（真实 secret-tool；macOS 上自动跳过），并在 CI 增加 `portable-linux-secret-service` job（ubuntu-24.04 + gnome-keyring）。**限制**：这是 Mac 上的 Linux 容器而非物理 Linux 机器；容器 keyring 用已知测试口令解锁；CI job 尚未在 GitHub Actions 实际执行。收据 `agent_os/build/pc1-secret-service-linux-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-1 Linux Secret Service 后端**——`traceweave-node init --secret-service SERVICE` 通过 `secret-tool`（Secret Service）保存身份/设备种子；状态目录只保留 `.secret-service` 与 `state.bin`，每条命令重新取回密钥。macOS 上用一个实现 `secret-tool store/lookup` 契约的桩完成演练：init、`add-memory`、`show`、`verify` 全部通过（状态 sha256 `3d482536…`），桩 store 中出现两条 item，目录无密钥文件。新增自动化测试 `secret_service_backend_keeps_keys_out_of_the_state_directory`（用桩而非真 libsecret；node 测试 15 项）。**限制（重要）**：真实 Linux/libsecret 运行时**未在本机验证**，只验证了 CLI 协议契约；Secret Service 的安全性取决于登录会话的 collection；工具缺失时后端直接报错、不静默回退到文件。收据 `agent_os/build/pc1-secret-service-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-2 Agent Session：短期的第三类身份**——补齐 Personal Identity / Device Identity / Agent Session 三概念中的最后一个。`session-create` 生成短期授权范围（名称 + capability/scope + 过期时间），存于节点本地 `sessions.json`（**不进 canonical state**，因此不会迁移）；`authorize --session` 创建的 grant 生命周期被 session 过期时间截断；`session-revoke` 撤销该 session 及其 grants；过期 session 不能再授权；`session-list` 显示 active/expired/revoked。演练：session TTL 600s，请求 9999s 的 grant 被截断到 session 过期点 `1763156900000`；session 未授权的 scope 被拒（`does not grant`）；真实 `file.write` 在 session 下执行一次；撤销后重试被拒（`Revoked`）；过期 session 授权被拒（`session expired`）；export/import 后 B 的 `session-list` 为空（会话不迁移），B `verify` 通过。新增自动化测试 `agent_sessions_are_short_lived_and_are_not_migrated`（node 测试 14 项）。**限制**：session 存在本地 JSON、不是密码学凭证/不签名请求；仅撤销 grants，已开始的副作用仍需核对；不替代 Proof 1。收据 `agent_os/build/pc2-session-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-2 恢复契约：新设备重建身份、旧设备撤销**——`traceweave-node init --recovery-secret SECRET` 用 PBKDF2-HMAC-SHA256（20 万轮、固定域盐）从高熵恢复秘密派生个人身份根（PRS 模拟）；`recover --in BACKUP --revoke-others true` 采纳加密状态备份：拒绝身份根不匹配的备份、清空 grants、所有任务标记 `needs_authorization`、按需登记本机设备、并用身份密钥撤销身份簿里其余设备。演练：old 与 new 用同一恢复秘密得到**相同身份指纹**（`cd1402e0…`），第三方不同秘密得到不同指纹；new 恢复后 1 条记忆 + 1 个任务、grants=0、`devices_revoked=2`（旧节点与旧手机都被撤销、新设备 active）、任务需重新授权、`verify` 通过（状态 sha256 `89b655e9…`）；错误恢复秘密与错误备份口令均被拒。新增自动化测试 `recovery_secret_rebuilds_identity_and_revokes_lost_devices`（node 测试 13 项）。**限制**：PRS 以高熵口令模拟，未实现 24 词助记词；身份种子仍以 0600 文件保存；备份口令与恢复秘密分离；不做离线撤销传播。收据 `agent_os/build/pc2-recovery-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-2 不可导出 Keychain 密钥（key agent）**——新增 `agent_os/node/macos/key_agent.c`（Security.framework helper：create/public/sign/delete）与 node 的 `--key-agent-tag` 后端：密钥以 `kSecAttrIsPermanent + kSecAttrIsExtractable=false` 创建，**私钥不出 Keychain**；状态目录只有 `.key-agent`（tag）与 `state.bin`，签名经 helper 完成。演练：init（用 identity 密钥签 enrollment）、`add-memory`、自撤销（用 identity 密钥签 revocation）、`verify` 全部通过（状态 sha256 `28f017b3…`）；helper 输出的 SPKI 与节点 `key` 输出一致。新增自动化测试 `key_agent_keeps_private_keys_non_exportable`（macOS 编译 helper 后运行；node 测试 12 项）。**Secure Enclave 探测失败并记录**：未签名 CLI 用 `kSecAttrTokenIDSecureEnclave` 创建密钥返回 `errSecMissingEntitlement (-34018)`；用 Apple Development 身份加 application-identifier/keychain-access-groups entitlements 签名后进程被 SIGKILL（无 provisioning profile 的 ad-hoc entitlement 不被接受）→ 结论：真正的 Enclave 密钥需要已签名且带 profile 的 app bundle。收据 `agent_os/build/pc2-keyagent-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-1 macOS Keychain 身份**——`traceweave-node init --keychain-service SERVICE` 把个人身份与设备 P-256 种子存进 macOS 登录 Keychain（generic-password，account `traceweave-identity`/`traceweave-device`），状态目录只保留 `.keychain`（服务名）与 `state.bin`；每条命令都是新进程，从 Keychain 重新加载密钥。演练：init 后目录无 `identity.key`/`device.key`；`show`、`add-memory`（设备密钥签名合并）、`verify` 全部通过（状态 sha256 `d2f15c11…`），设备指纹跨进程稳定；Keychain 里可见两条 item。新增自动化测试 `keychain_backend_keeps_keys_out_of_the_state_directory`（macOS 执行，Linux 跳过；node 测试 11 项）。**限制**：仍是受 Keychain 保护的软件种子，不是 Secure Enclave 生成/持有的密钥；未使用 `kSecAccessControl`/生物识别门控；Linux secret-service 未实现。收据 `agent_os/build/pc1-keychain-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-3 引擎替换：任务身份与历史不依赖执行器**——node 新增两个可替换引擎：Rust 原生 SHA-256 与外部 `openssl dgst -sha256` 进程，命令 `engine-run --engine native|openssl` 需要 `engine.run` 能力且 **scope 按引擎区分**。演练：无 grant 被拒（NoGrant）；同一 goal 的两个任务分别在 native / openssl 上执行同一输入，**摘要相同**（`c2f99173…`），证据条目分别记录引擎名，任务 id 保持独立；用 native 的 grant 去跑 openssl 被拒（ScopeMismatch）；任务视图 open work 为空，`verify` 通过（状态 sha256 `00bfe172…`）。新增自动化测试 `engine_swap_preserves_task_identity_and_requires_its_own_grant`（node 测试 10 项）。**限制**：引擎只做摘要计算，没有 LLM 推理/模型文件参与；引擎无关的规划未演练；不替代 Proof 1。记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)，收据 `agent_os/build/pc3-engine-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-3 真实能力：文件写入恰好一次**——node 新增 `effect-execute` 真实能力适配器（`file.write`，写入 `D/effects/<scope>`，先过 policy、先把 attempt 持久化、写后记录 sha256；`--crash-after-write true` 在真实写入后立即以非零退出模拟崩溃）。演练：无 grant 时被拒且不落文件；授权后真实写入 `report.md`（16 B，sha256 `010bc6e3…`）后模拟崩溃，任务视图显示 `effects_needing_reconciliation=["write-1"]`；把 checkpoint 移到节点 B（grant 不迁移），B 未核对前 `effect-execute` 被 `NeedsReconciliation` 拒绝且 B 目录无文件；`reconcile-effect succeeded` 后再次执行被 `AlreadyPerformed` 拒绝且仍无文件；`verify` 通过（B 状态 sha256 `0791a2ef…`）。新增自动化测试 `real_file_effect_is_written_once_and_never_replayed`（node 测试 9 项）。**限制**：能力是文件写入而非日历/邮件/支付；未替换模型执行；崩溃是进程退出模拟而非断电。记录更新 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)，收据 `agent_os/build/pc3-real-20261114/receipt.json`（本地）。
- 2026-11-14：**PC-3 启动：跨设备任务连续性（resume ≠ replay）**——`traceweave-node` 新增任务生命周期命令：`task`（恢复视图）、`authorize`（任务级 grant，带 TTL）、`begin-effect`（先过 policy 再落 checkpoint）、`finish-effect`（succeeded/failed/unknown）、`reconcile-effect`（核对未知结果）、`complete-step`、`resume`（标记需重新授权）；`portable` 的 `ResumeView` 增加序列化。演练：A 上任务在无授权时 `begin-effect` 被拒（NoGrant）；授权后 op-1 以 `unknown` 结束；导出到 B 时 **grant 未迁移**（dropped=1），B 的恢复视图显示 `needs_authorization=true`、`effects_needing_reconciliation=["op-1"]`；B 未授权重试被拒，授权后重试被 `NeedsReconciliation` 拦下；`reconcile-effect succeeded` 之后再次 `begin-effect` 被 `AlreadyPerformed` 拒绝（成功副作用永不重放）；完成 step 后 open work 为空、`verify` 通过。新增自动化测试 `task_continuity_resumes_on_another_node_without_replaying_effects`（node 测试 8 项）。**限制**：外部副作用是模拟的，没有真实日历/邮件/支付调用；未替换模型执行；不替代 Proof 1。记录 [pc3_task_continuity_2026-11-14.md](pc3_task_continuity_2026-11-14.md)，收据 `agent_os/build/pc3-20261114/receipt.json`（本地）。
- 2026-11-14：**Proof H v3：真实用户数据的设备签名 handoff 在 macOS 验签通过**——把生产 0.1.5 导出的真实档案（2 条真实记忆，档案 sha256 `8f22312c…`）送进调试验证包的外部目录，`SignedHandoffActivity` 新增 `SIGN_ARCHIVE` 模式：用与生产相同源码的 `MemoryArchive.decrypt` 解密真实档案、转成 canonical v2（记忆合成时钟 `{android:1}`、跳过 3 条 task 墓碑、JSON 转义与 Rust serde 布局一致），再用验证包 Keystore P-256 密钥签 `TWPH1`（handoff 451 B，state sha256 `55d7f442…`）。Mac 端 `import-signed` 按 SHA-256(SPKI) 解析设备、验签后合并：**2 条真实记忆**进入节点、grants 0、`verify` 通过（node 状态 sha256 `55d60cb0…`）。负向：篡改签名被拒；撤销点早于签名则拒收（`untrusted device`），撤销点晚于签名则作为历史接受。期间修掉 scoped storage 读取问题（改经 `getExternalFilesDir`）。**限制**：签名者仍是调试验证包而非生产应用密钥；口令经 adb intent extra 传入；真实生产密钥导出需要独立的 Track B 应用构建；不替代 Proof 1、不改变 0.1.5 门槛。收据 `agent_os/build/proofh-20261113/receipt-v3.json`（本地）。
- 2026-11-13：**Proof H v2：Android 硬件密钥签名的 handoff 在 macOS 验签通过**——新增 `TWPH1` 信封（`signed_at | SPKI | canonical v2 state | DER ECDSA`，签名覆盖 `traceweave-portable-handoff-v1 || signed_at || state`）与节点 `import-signed`：设备由 **SHA-256(SPKI)** 在身份簿里解析，不再依赖调用方标签；验签后才合并，信任/撤销窗口仍生效。Android 侧新增验证包活动 `SignedHandoffActivity`：用 Android Keystore 不可导出 P-256 密钥（SHA256withECDSA/DER）签名一段合成 canonical v2 状态（1 记忆 + 1 任务），写 `TWPH1` 文件；`adb pull` 后在 macOS 解析并导入：指纹 `a4bd377f…` 匹配、签名通过、1 记忆 + 1 任务合入、`verify` 通过。负向验证：篡改签名被拒（`handoff signature does not verify`）、未注册密钥被拒、撤销点之后签名被拒（`untrusted device`）、撤销点之前仍作为历史接受。新增加速测试：Java 端手写 canonical JSON 被 portable 测试钉死（`android_java_canonical_handoff_json_stays_canonical`，sha256 `3ffaed9d…`），格式漂移会在宿主测试失败。node 测试 7 项（新增 signed handoff 2 项），portable 31 项。**限制**：签名的状态是合成的（0.1.5 冻结、无导出器）；验证包用的是自己包内的 Keystore 身份，非生产应用设备密钥；真实用户数据的签名导出需要 Track B 的 Android 构建。收据 `agent_os/build/proofh-20261113/receipt-v2.json`（本地），记录见 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。
- 2026-11-13：**Proof H v1 真机执行（Android → macOS）**——在 Pixel 6a 的 0.1.5 应用里走正常「加密导出」流程（设置 → 加密导出 → 确认 → 口令 → 系统保存），导出 `agent-os-memory-20261113.taos`（4094 B，sha256 `8f22312c…`，2 条记忆、0 任务、3 条 task 墓碑、10 条审计），**未改动应用任何代码**；`adb pull` 后在 macOS 用 `traceweave-node from-archive` 解密并转换为 portable v2（2 条记忆、0 任务、0 grants、跳过 3 条 task 墓碑），`merge-state` 合入参考节点，`show` 显示 2 条记忆、`verify` 通过（规范字节/审计链/身份簿）。随后在全新节点上撤销 `android-pixel6a` 标签：撤销点之后的合并被拒（`untrusted device …`），撤销点之前的历史仍可合并且 `verify` 通过。收据 `agent_os/build/proofh-20261113/receipt.json`（本地），说明页 [proof_h_heterogeneous_2026-11-13.md](proof_h_heterogeneous_2026-11-13.md)。**限制（已写入记录）**：档案无设备签名、信任来自用户口令与带外转移；导入身份标签不是手机硬件密钥；无向量时钟（合成 `{device:1}`/`{device:2}`）；手机审计链未迁移；task 步骤细节丢失；**Proof H v1 不能替代 Proof 1，也不解除 0.1.5 的 `BLOCKED_BY_HARDWARE`**。
- 2026-11-13：**Proof H 路径：Android 档案 → 便携状态**——`traceweave-node` 新增 `from-archive` 与 `merge-state`：按冻结的 0.1.5 `MemoryArchive` 格式（`TAOS` 头、PBKDF2-HMAC-SHA256 60 万轮、AES-256-GCM、AAD=37 字节头）在 macOS 上解密 Android 导出的档案，把 memories、memory 墓碑与 tasks 转成 canonical v2 状态；`merge-state` 复用网络导入同一套信任/撤销检查（撤销点之后的档案被拒，撤销前历史可合并），grants 仍不导入。因档案不含向量时钟，转换器为活记录分配 `{device:1}`、为墓碑分配 `{device:2}`，并记录「不重建 plan 步骤细节」的限制。顺带修掉一个真实缺陷：`merge_memory` 之前把墓碑结果存成空列表，后续 live 记录会**复活**已删除记忆；现在保留墓碑候选（`value:None`），新增 `live_memory_count`/`tombstone_count`/`is_tombstoned`，并加「墓碑在后续 live 记录后仍不可复活」的回归测试；state golden 摘要更新为 `21edc3c0…`。CLI 验收测试增至 **5 项**（新增：合成 Android 档案转换并合并、墓碑排除与保留、错误口令失败；撤销后档案拒收/撤销前历史接受），portable 测试 **30 项**。**未做**：真实手机导出的 Proof H 收据尚未执行。
- 2026-11-13：**PC-1 启动：macOS 无界面参考节点**——新增 `agent_os/node`（`traceweave-node`，可执行文件），在 macOS 上跑通「非 Android 宿主」：`init` 生成个人身份与设备密钥（raw P-256 seed，0600）、用个人身份密钥给自己设备签 `DeviceEnrollment`；`trust`/`revoke` 用身份密钥注册或撤销对端设备；`add-memory` 以设备身份发起经 `merge_memory_from_device` 的记忆合并；`add-task` 写任务检查点；`export`/`import` 用 PBKDF2-HMAC-SHA256（10 万轮）+ AES-256-GCM 加密 canonical v2 状态封套，导入前先查本地身份簿是否信任该设备在 `signed-at` 时刻、只合并记忆、只补缺失任务、**显式丢弃 grants**，并记审计；`verify` 校验规范字节、审计链与身份簿。3 项 CLI 验收测试：两节点共享同一身份交换加密状态并重启恢复（grants=0）、错误口令与篡改封套被拒、撤销后记录被拒而撤销前历史仍可导入。**研究级限制**（写进 crate README）：软件密钥而非 Secure Enclave、口令经命令行、`--signed-at` 由调用方提供、身份簿需带外共享。**未做**：与 Android 的 Proof H 端到端（Android 侧尚未导出 v2 封套）；真实 macOS Keychain/Enclave 适配。
- 2026-11-13：**状态格式 v2：身份并入 canonical envelope**——`STATE_FORMAT_VERSION` 升到 2，`SubstrateState` 增加可选 `identity: IdentityBook`（无根密钥的 book 非法，缺失用 `None` 显式表达）；`canonical_bytes()` 先规范化 grant 排序与根密钥历史，再要求 v2 规范字节。兼容策略：`from_bytes` 接受 v1 旧封套并**在内存升级**为 v2（重新编码一律 v2），`from_canonical_bytes` 只接受 v2 规范字节，对 v1 明确报 `UnsupportedVersion`；未知版本仍拒绝。新增 `merge_memory_from_device(device_id, signed_at, …)`：身份 book 存在时，撤销点之后签名的记录一律 `UntrustedDevice` 拒收，撤销点之前的历史记录仍可合并，未知设备同样拒绝。测试新增 4 项（`tests/state_identity.rs`）：v1→v2 迁移且重编码等于 v2 规范字节、撤销后记录被拒/撤销前历史可合并/未知设备被拒、身份 book 随规范封套往返、恢复保留身份与记录但清空授权；state golden 摘要更新为 `4e05e0c3…`。portable 测试总数 **29 项**。**未做**：Android 适配器仍未读写 v2 封套；PC-1 参考节点与 Proof H 未开始。
- 2026-11-13：**PC-2 身份模拟落地**——在 portable crate 新增 `src/identity.rs`：`IdentityBook` 管理根密钥历史与设备表；`DeviceEnrollment` / `DeviceRevocation` / `IdentityRotation` 都是对规范载荷的 DER ECDSA 签名，记录携带 signer 公钥；`enroll` 只接受在记录时刻仍有效的根密钥签名，撤销后该设备签名时间晚于撤销点的记录一律拒收、撤销前的历史记录仍有效；`rotate` 旧钥签发、新钥生效，旧钥之后不能再注册设备。`recover_state` 实现「历史可迁移、权限不继承」：保留记忆/任务/审计，清空全部 grant，任务标记 `needs_authorization`，恢复前 in-flight 的副作用仍要求核对而非重放。`reuse` 依赖增加 `p256`。新增 `tests/identity.rs` 6 项测试（注册/撤销/历史接受、伪造与过期签名、恢复清空授权、轮换后旧钥失效、规范字节往返与非规范顺序拒绝、错误版本拒绝），身份 golden 摘要 `0578a9ca…` 钉死。portable 测试总数 **25 项**。**未做**：身份记录尚未并入 canonical `SubstrateState`（留待格式版本升级与迁移测试）；无真机硬件密钥证据；威胁模型复核待外部人。
- 2026-11-13：**PC-0 语义收敛 + PC-2 身份边界设计**——①新增 `tests/golden.rs`：固定合成状态（并发记忆候选、墓碑、任务检查点、授权、审计链）的规范字节 sha256 固定为 `bf57923a…`，任何字段顺序/映射顺序/授权排序/审计编码变化都会让测试失败，跨 OS 必须产生同一摘要；②新增 `tests/core_parity.rs`（dev-dependency `agent-os-core`，仅测试用）：对墓碑、并发编辑、时钟支配、同一时钟冲突、`resolve` 五类夹具逐项对比 portable 与现有 Rust 实现的合并结果，两边语义一致；③新增 `docs/portable_identity_recovery_design_2026-11-13.md`：把 PC-2 的身份边界先定下来——PRS（离线恢复秘密）派生 Personal Identity 签名根，设备用不可导出硬件密钥并靠 `DeviceEnrollmentRecord`/`DeviceRevocationRecord` 注册与撤销，Agent Session 是短期授权；恢复流程只迁移记录、不继承授权，含威胁模型表（丢机、离线撤销窗口、恢复材料被窃、撤销设备重放等）与 5 个待创始人决定的问题。portable 测试增至 **19 项**（13 契约 + 2 适配器 + 3 语义对齐 + 1 golden）。CI `portable-core` job 因 dev-dependency 需要编译 core，超时调到 20 分钟。**未做**：PC-2 的记录类型与模拟测试尚未实现；Android 适配器仍未改用 canonical envelope。
- 2026-11-13：**PC-0 启动：平台中立的 portable 核心**——新增 crate `agent_os/portable`（`traceweave-portable`，无 Android/JNI/Keystore/SQLite/UI 依赖），把基底的四处契约先落成代码：①记忆版本合并（沿用 `causal_memory` 语义：墓碑永久删除、并发编辑保留候选、`resolve` 推进选择方时钟）；②任务检查点（`begin_effect` 对 in-flight/unknown 拒绝盲重试，`finish_effect` 记录结果，`reconcile_effect` 处理进程崩溃后的未知结果，成功副作用永不重放）；③顺序无关的策略判定（`authorize`：Allowed > Revoked > Expired > Scope/Task/Agent 不匹配 > NoGrant，与存储顺序无关）；④SHA-256 审计链与 `AuditAnchor`；⑤`SubstrateState` 规范封套：`BTreeMap` + 固定 grant 排序，解码后重编码不一致即判 `NonCanonical`。适配器只通过 `DeviceIdentityPort` / `StateStorePort` / `AuditAnchorPort` 三个 trait 接入。15 项测试通过（13 项契约 + 2 项适配器对齐：同一逻辑状态经内存与文件两种适配器得到相同规范字节、设备身份只经 `DeviceIdentityPort` 接入），含「崩溃后恢复必须核对、不得重放」「不同插入顺序产生相同规范字节」「篡改审计链被拒」，无编译警告。CI 新增 `portable-core` job，`license` job 的 cargo-deny 也覆盖该 crate。**未做**：Android 适配器尚未改用该 crate 的状态层；macOS/Linux 端到端夹具与 Proof H 尚未开始。
- 2026-11-13：**定位调整：Portable Substrate 成为并行主线**——不再把「增加 Android 功能」当作主进度，改为把个人计算系统从 Android 宿主中提取出来。定义「设备无关」为三条保证：身份独立（个人身份 ≠ 设备身份）、状态独立（记忆/任务/检查点/授权历史可跨设备恢复）、能力可替换（设备与模型按能力参与，无权则拒绝）。架构改为「可移植基底 + 设备/模型/能力适配器」三层，并明确身份模型为 Personal Identity / Device Identity / Agent Session 三种生命周期。启动四条工作线：PC-0 可移植 Rust 核心（平台中立状态机与序列化，无需第二台设备）、PC-1 macOS/Linux 无界面参考节点、PC-2 身份与恢复契约（先设计后移植）、PC-3 任务连续性（不重放外部副作用）；新增 **Proof H**（Android ↔ macOS 记忆连续性，不能替代 Proof 1）。发布维持双轨：Track A 冻结 0.1.5，只修 Proof 1 关键缺陷，验收保持 `BLOCKED_BY_HARDWARE`；Track B 在独立分支推进，不改冻结数据库、线协议与发布状态。README（中英）与 [portable_substrate_positioning_2026-11-13.md](portable_substrate_positioning_2026-11-13.md) 已全面改写；`agent_os/README.md` 与 Proof 1 计划加了范围提醒。**未开始实现**：PC-0 的代码抽取与 Proof H 尚未动工，本轮只更新定位与计划。
- 2026-11-13：**当前 main 的设备证据补齐（单机）**——在许可切换与两次依赖升级之后重编 0.1.5（versionCode 6）：用当前 `main` 交叉编译 `libtraceweave_sync.so`（含 p256 0.14 / crypto-bigint 0.7.11），APK `sha256 007e7bfe…`、签名 `9effee32…`、`source_commit=9a9d2a5`（代码与 `98ad47f` 相同，构建树干净）。安装到 Pixel 6a（Android 17/API 37）后：审计页「10 条事件链完整，10 个链头已用设备密钥锚定」仍绿；设备套件 **48/10/20 全过**（RUN_SUITE/TASK_CENTER/RUN_DOCUMENTS）；权限回归通过——权限集合与 v0.1.4 逐项相同，`BIND_SUBSTRATE` 仍为 `dangerous` 且 `SubstrateService` 导出时要求该权限，运行时授权状态与既有基线一致，今日无崩溃记录；安装包 sha256 与构建产物一致。**未验证**：仍是单机，Proof 1 的双机 LAN/配对/丢响应/撤销重放未执行。收据 `agent_os/build/device-main-20261113/evidence_20261113.json`（本地构建目录，未入库）。
- 2026-11-10：**许可切换：AGPL 分层 + CLA 1.0（决定 #20–#37）**——全仓从 Apache-2.0 切到分层许可：应用/运行时/服务/CLI/原生代码/构建脚本为 `AGPL-3.0-or-later`，客户端 SDK、示例 agent、协议 Schema 与 libp2p 传输探针为 `Apache-2.0`，文档为 `CC-BY-4.0`，品牌资产为 `LicenseRef-Inceptless-Brand`（`agent_os/branding/`）。根 `LICENSE` 换成 AGPL 全文，`LICENSES/` 放四份官方全文（记录来源 URL + sha256），`REUSE.toml` 声明生成物/JSON/二进制/冻结证据（`artifacts/`、`field_telemetry/`、`pixel_physical/`、`data/` 字节未动），773 个源文件加 SPDX 头，`reuse lint` 2059/2059 通过。`data/` 按类型拆分：`ACCEPTANCE.txt`/`SHA256SUMS` 归 CC-BY-4.0，两个 `.py` 归 AGPL。清单与 `CITATION.cff` 更新，`NOTICE` 新建；新增 `deny.toml` 依赖许可策略与 `deny-permissive.toml`（Apache 组件只允许宽松依赖闭包），CI 新增 `license` job（钉 `reuse==6.3.0` 的 venv + cargo-deny + permissive 检查）。DCO 换成 **CLA 1.0**：`CLA.md` 逐字复制（`cmp` 一致，sha256 `00fb374c…`），`CONTRIBUTING.md` 写签署链接 `https://cla-assistant.io/haeliotang/traceweave` 与「PR 只有 `license/cla` 通过才合并」，`GOVERNANCE.md` 同步，新增 PR 模板。AGPL §13：应用设置页新增「Source」入口，构建时把 `git rev-parse HEAD` 写进 APK 资源（`source_commit`），默认指向 `/tree/<commit>`，可在资源/偏好覆盖仓库地址。分 12 笔 `license:` 提交后 `--no-ff` 合并为 `90b8389`，许可历史提交 `9fdc9c2`；远端 CI 四个 job 全绿，`gh api … .license.spdx_id` 变为 `AGPL-3.0`。**已发布版本不追溯**：`v0.1.0`–`v0.1.4` 永远保持 Apache-2.0。**未验证/未做**：不在发布、不改版本号；首个携带分层许可的版本需在发布说明写明旧版本仍为 Apache-2.0。收据见本地 `~/.claude/plans/licensing-1110/traceweave-report.md`（未入库）。
- 2026-11-10：**依赖安全升级：SQLite 与 P-256（决定 #40、#45）**——①RUSTSEC-2026-0459（内置 SQLite 页缓存未初始化，medium）：`agent_os/core` 与 `agent_os/tests/libp2p_retry` 的 `rusqlite 0.40.2 → 0.41`，`cargo update -p rusqlite` 只动 `libsqlite3-sys 0.38.2 → 0.39.1`（捆绑 SQLite 3.54.1 > 3.54.0 修复线），两个 lockfile 更新，无 API 适配；`cargo audit` 两个 crate 均不再报该公告。②RUSTSEC-2026-0387（crypto-bigint 0.5.5 恒定时间运算缺陷）：`agent_os/sync` 的 `p256 0.13 → 0.14`，`elliptic-curve 0.14.3` 带入 `crypto-bigint 0.7.11`，`cargo update -p p256`；其余 lockfile 经查无 crypto-bigint，未动。线格式逐字节不变：固定私钥/消息下 p256 0.13 与 0.14 的 SPKI、SEC1 公钥与 DER 签名完全相同，新代码验旧签名通过，新增仓库内回归测试 `verifies_p256_keystore_der_vectors_from_p256_0_13`（+篡改拒绝），sync 17 项全绿。两笔分支分别 `--no-ff` 合并为 `3ba7bf4`、`a1d70ba` 并推送；`cargo audit` 对这两个公告清零，其余既有公告集合与升级前逐条一致；CI 四 job 全绿，无版本号/发布改动。本地 `pytest` 仍为既有 1 条失败（`test_proof_verifier_process`）。收据见本地 `~/.claude/plans/sqlite-1110/` 与 `~/.claude/plans/followups-1110/`（未入库）。
- 2026-11-07：**首轮同步丢响应恢复**——复审发现 bootstrap 边界缺口：链条未建立时接收端接受请求、写入 C1，但历史为空；首次响应丢失后重试携带全零 challenge，必然 `challenge_mismatch`，只能删配对。修复：`expected_challenge` 为空时**只接受预定义的 32 字节全零 challenge**（否则 `bootstrap_challenge_invalid`），并把该零值记录为已接受的历史值，使首轮丢失进入与后续相同的受限恢复路径（重发 C1、不推进、不重置）。`ChallengeChainHostTest` 改用真实 32 字节零值并新增"非零 bootstrap 拒绝"和"bootstrap → 首响应丢失 → 重载持久状态 → 重试恢复 → 正常推进"用例；Proof 1 计划把"首次丢响应"与"已建立链条后丢响应"拆成两个独立步骤。preflight `ok`；设备安装后审计页仍绿、设备套件 48/10/20 全过；宿主 96 项。**未验证**：双机首次同步丢响应仍待第二台设备。收据 [bootstrap_recovery_0_1_5_20261107](../artifacts/agent_os/next_stage/bootstrap_recovery_0_1_5_20261107.json)。
- 2026-11-07：**0.1.5 第二轮发布前收口（LAN + 失步恢复）**——按第三轮复审修两个 P0：①局域网接通：Rust 新增 `SyncTransport.nativeServeAddressOnce`，服务端监听 `/ip4/0.0.0.0/tcp/47960`（仍走 Noise + Ed25519 绑定 + 允许列表）；拨号优先使用 `sync_cursor.last_address` 的 `/ip4/...` 地址、否则回退 loopback；成功后回写实际地址，不再覆盖成 127.0.0.1；配对卡携带本机 site-local IPv4 且粘贴后随配对保存。②响应丢失恢复：接收端保留最近三次已签发 challenge（schema 20 `previous_challenges`），请求带历史 challenge 时进入**恢复模式**（重发当前 challenge、不推进状态），未知 challenge 仍拒绝；规则抽成 `ChallengeChain` 并加宿主测试（bootstrap/正常推进/恢复/不推进/收敛重试/未知拒绝），96 项全绿。③Proof 1 范围收窄为「跨设备记忆连续性与同步信任」，任务/授权/完整审计历史列为独立证明，并加入丢响应、双向丢响应、重启后重试、地址不被覆盖四条故障步骤。构建坑：Homebrew rustc 遮蔽 rustup，文档改为固定 `RUSTC=$HOME/.cargo/bin/rustc` 并记录。设备实测 schema 19→20 迁移、审计页仍绿、设备套件 48/10/20 全过；preflight `ok`（含 0.1.4→0.1.5 升级检查）。**未验证**：双机 LAN 握手与丢响应恢复仍待第二台设备。收据 [lan_recovery_0_1_5_20261107](../artifacts/agent_os/next_stage/lan_recovery_0_1_5_20261107.json)。
- 2026-11-07：**0.1.5 发布前安全收口**——按外部复审修四项：①文档漂移：Proof 1 计划改为要求 0.1.5 并说明 ≤0.1.4 会被 `not_bound` 拒绝，协议 §12 与决策 A2 的"码配对无 P-256 指纹"旧结论已改为正确描述。②配对卡升级为 `TRACEWEAVE-PAIRING-CARD-2`，校验和覆盖 fingerprint/peerId/**address**（长度前缀 + 域分隔），新增地址篡改与注入测试；明确校验和只是复制/输入检查、不是认证。③跨会话重放：绑定信封升级 `TWX3`，签名覆盖时间戳（120 秒窗口）、滚动 challenge（请求必须回显对端上次签发值、响应签发新值）、ack（响应回显请求 nonce）；schema 19 新增 `sync_binding` 持久化挑战状态，新配对重置。④测试：宿主 95 项全绿（绑定测试覆盖 bootstrap、挑战链、挑战不匹配、ack 不匹配、指纹不符、篡改、过期/未来时间戳、nonce 重放、旧格式、截断）；preflight `ok`；设备实测 schema 18→19 迁移、审计页仍绿、设备套件 48/10/20 全过。**未验证**：双机挑战链与真实重放尝试仍待 Proof 1。收据 [replay_hardening_0_1_5_20261107](../artifacts/agent_os/next_stage/replay_hardening_0_1_5_20261107.json)。
- 2026-11-07：**带外配对（0.1.5 续）**——①修正上一轮的错误假设：Android 调用 `nativePairDial/Serve` 时传入的本来就是 `DeviceIdentity.fingerprint()`（P-256），Rust SAS 也已绑定双方指纹与传输公钥，因此码配对可以记录对方 P-256 指纹并参与通道绑定；不再把码配对标记为"无 P-256 绑定"。②新增带外配对卡 `TRACEWEAVE-PAIRING-CARD-1`（fingerprint/peerId/可选 multiaddr + 8 位十六进制校验和），配对对话框提供「复制配对卡（带外）」「粘贴配对卡」，用户自己把文本送到另一台设备。③移除指纹路径里"显示 6 位码自己比对自己"的伪校验，改为显式「确认信任这个指纹？」弹窗，文案说明只有亲手带过来的指纹才安全；`SyncPairing` 删除 `pairingNonce/code`，新增 `pairOutOfBand`。宿主新增 `test_pairing_card`（95 项全绿）；preflight `ok`；设备实测 0.1.5 安装、配对对话框出现两个卡片按钮、复制后粘贴能填满字段、OOB 确认弹窗正常、取消后已配对设备仍为 0、设备套件 48/10/20 全过。**未验证**：真正的两台设备之间的卡片交换与码配对仍需要第二台手机。收据 [oob_pairing_20261107](../artifacts/agent_os/next_stage/oob_pairing_20261107.json)。
- 2026-11-07：**P-256 通道绑定（0.1.5，schema 18）**——同步载荷在加密通道内再包一层 `TWX2` 信封：SPKI + 32 字节随机 nonce + ECDSA-SHA256 签名，签名覆盖双方 P-256 指纹、nonce 与载荷摘要；接收方要求 `SHA-256(SPKI)` 等于配对时记录的对方指纹（常量时间比较），nonce 5 分钟内单次有效，失败即 fail-closed 并写 `sync_binding_rejected:<reason>` 审计事件。schema 18 在 `pairings` 增加 `p256_fingerprint`：指纹配对写入，6 位码（Rust SAS）配对拿不到对方 P-256 指纹，因此该路径的配对显示「无 P-256 绑定」并拒绝同步、提示改用指纹重新配对；≤0.1.4 的裸载荷以 `not_bound` 拒绝，协议要求两端 ≥0.1.5。宿主新增 `test_transport_binding`（合法、他钥、错误期望指纹、篡改载荷、重放 nonce、方向反转、旧格式、截断信封），94 项全绿；preflight `ok`（0.1.4→0.1.5 升级检查已跑）；设备实测 0.1.5 安装、schema 17→18 迁移、审计页仍绿、设备套件 48/10/20 全过。**未验证**：没有第二台物理设备，跨设备的绑定交换尚未端到端执行。收据 [p256_channel_binding_20261107](../artifacts/agent_os/next_stage/p256_channel_binding_20261107.json)。
- 2026-11-07：**发布 0.1.4（versionCode 5）**——把 P0/P1/P2 与四轮设计决策一起发出：schema 13→17（审计链只追加、锚点基线移出 DB、摘要 v2、档案逐行校验与来源标记、记忆版本与历史、同步种子 Keystore 包裹、单调时钟、Substrate 权限与 Agent 撤销、前台胶囊、刷新去重、edge-to-edge、迁移保护、日志清洗与脱敏对齐、记忆详情崩溃修复）。发布流程按文档执行：干净树提交 `ca2cffa`、CI 绿、preflight `ok`（含 0.1.3→0.1.4 升级检查，`skipped` 为空）、tag 指向该提交、6 个资产、`verify_github_release: ok=true`、正文无占位符且带侧载标注、设备套件 48/10/20 全过、设备上 `versionName=0.1.4`。收据 [release_0.1.4_20261107](../artifacts/agent_os/next_stage/release_0.1.4_20261107.json)。
- 2026-11-07：**决策落地第 4 轮**（Agent 可见性、档案上限、单调时钟、文档决定）——①schema 17 `agent_links`：注册即记录身份并弹「已连接 Agent」通知（包名+签名前缀）；设置里可逐条撤销（清会话与 Broker 授权）；每 UID 最多 4 会话。未做注册前确认门（会破坏现有 SDK 调用序列）。②档案上限：审计超过 2 万条时只导出最新可容纳部分并标记 `auditTrimmed`，导出确认框明确「更早事件留在本机」；校验从首行 prevHash 起算。未做链压缩（会重写历史）。③`nextLocalClock()`：以持久化的最大已发放时间兜底，墙钟回拨不再产生更旧的编辑（编码与合并逻辑不变，属 HLC-lite）。④文档：README 中英写明单写者假设与跨设备未验证；签名决策文档新增 §8（保持开发密钥侧载、不申请商店，以及未来迁移路径）；发布流程加入「不可降级」提醒。⑤决策登记表补齐全部 14 项状态。设备验证：schema 16→17 迁移正常、审计页仍绿、记忆详情显示历史 2 条；设备套件 48/10/20 全过；宿主 93 项。收据 [decision_round4_20261107](../artifacts/agent_os/next_stage/decision_round4_20261107.json)。
- 2026-11-07：**决策落地第 3 轮**（记忆历史 + 崩溃修复）——①schema 16 新增 `memory_history`：编辑/删除前保存旧内容（每条最多 5 份），记忆详情新增「历史版本（n）」与「恢复此版本」，恢复前先记录当前内容。设备验证：把 `GroupingCheckFact` 改成 `-v2` → 详情显示历史 1 条 → 恢复后列表内容回到原值。②顺带修掉一个**自 bfec720 起就存在**的崩溃：`MemoryDetailPanel.context()` 递归调用自身，打开任意记忆详情即 `StackOverflowError`（此前测试从未打开过记忆详情）。收据 [decision_round3_20261107](../artifacts/agent_os/next_stage/decision_round3_20261107.json)；宿主 93 项、设备套件全过。
- 2026-11-07：**决策落地第 2 轮**（身份、配对、可见性）——①同步种子改由 `SeedVault` 用不可导出的 Keystore AES-256-GCM 包裹（旧明文 `sync_seed` 一次性迁移并删除）；密钥丢失时不再静默换新身份。②配对两条路径都要求输入对端显示的 6 位码，`SyncPairing.confirm` 常量时间比较；纯指纹码的局限已在收据中注明。③主界面状态卡直接以红字显示「本机有 N 条记录无法解密」，不再只藏在设置里。④数据区增加换机指引（用加密档案，说明为何排除系统备份/迁移）。⑤schema 15：`audit.origin` 区分 local/imported，审计页与 TSV 导出标注 [导入]；TSV 转义制表/换行并抑制公式注入。⑥审计页永久提示「锚点基线曾一次性重建」。设备验证：schema 14→15 迁移后审计页仍绿并显示基线提示；设备套件 48/10/20 全过；宿主 93 项。收据 [decision_round2_20261107](../artifacts/agent_os/next_stage/decision_round2_20261107.json)。
- 2026-11-07：**决策落地第 1 轮**（日志与校验）——①日志清洗：配对 payload/SAS 与无障碍节点文本不再进 logcat；诊断导出的崩溃原文改经清洗（只留异常类型、去绝对路径），note 改为「尽力而为」。②无障碍：密码节点在离开服务前被掩码（`is_password`），截图仅 API 30+ 且系统自身拒绝 `FLAG_SECURE` 窗口。③脱敏双路径对齐：抽出纯 Java `RedactionRules`，Rust 规则同步覆盖 password/passwd/token/secret/密码/口令、AKIA、JWT，两侧共用同一组用例。④审计摘要 v2：schema 14 新增 `digest_version`，新行用长度前缀摘要（消除 `|` 拼接歧义），旧行保持 v1 使既有链与锚点继续有效。⑤档案校验：导出按 rowid（链序）并携带逐行 `prevHash/hash/digestVersion`，导入逐链校验 + 校验 `auditCount` 与声明头；顺带修掉「导出按 occurred_at 排序而头按 rowid 取」导致的自我校验失败；接受 `system` 这类非 UUID 审计主体。⑥`appendAudit` 加进程内锁，避免多实例并发分叉。设备验证：schema 13→14 迁移后审计页仍绿；导出→导入往返通过逐行校验并提示「档案已导入」；logcat 敏感行计数 0；设备套件 48/10/20 全过；宿主 93 项、Rust 92 项。收据 [decision_round1_20261107](../artifacts/agent_os/next_stage/decision_round1_20261107.json)。
- 2026-11-07：**设计决策登记**——把复审中无法由代码单方面定论的项整理成 [design_decisions_20261107](design_decisions_20261107.md)：🔴 需拍板 6 项（第三方 Agent 信任模型、同步通道 P-256 绑定、锚点威胁模型边界、审计保留策略、双密钥回退语义、生产签名与托管），🟡 建议确认 8 项（配对码校验、日志敏感面、导入事件来源、记忆历史版本、换机迁移引导、向量时钟、多设备并发、schema 降级），🟢 工程项 10 条（日志清洗、脱敏规则合一、摘要长度前缀等）。同时核实「导出顺序用 occurred_at」一项在当前代码已不成立（全部按 rowid）。
- 2026-11-07：**P2 发布与文档修复**——①已发布正文：v0.1.0 去掉「（未填写）」并与自身资产对齐，四个版本全部补「开发密钥侧载」标注（资产未改动）。②`verify_github_release.py` 收紧：多余资产即失败、校验 tag/草稿/正文；`build_report.json` 记录 `git_commit`/`git_dirty`，打包脚本拒绝脏树、缺 commit 或残留占位符，生成的正文自带侧载段落。四版本复验全部 `ok=true`。③文档对齐：README 增加下载/安装与权限说明、修正 §7 包名与过期括号、同步状态改为一致口径、隐私章节记录真实生产读取（仅结构字段）；中文 README 修正 GBNF/规则规划与后台同步表述；发布流程文档重写为八条强制规则；SECURITY 更名并补充权限要求；`agent_os/README.md` 加现状横幅；CONTRIBUTING 修链接；新增 GOVERNANCE / CODE_OF_CONDUCT / CITATION。收据 [p2_docs_release_20261107](../artifacts/agent_os/next_stage/p2_docs_release_20261107.json)；宿主 91 项测试。
- 2026-11-07：**P1 修复**——①胶囊前台化：`startForeground` + 常驻低优先级通知，服务类型从 `microphone` 改为 `specialUse`（原类型在 RECORD_AUDIO 未授权时直接失败），隐藏时 `stopForeground` + `stopSelf`，配置变更恢复隐藏状态；设备验证 `isForeground=true foregroundId=4801 types=0x40000000`、通知文案「Traceweave 胶囊运行中」、隐藏后服务与通知计数均为 0。②主界面刷新：改用 `taskListSignature()` 单条 COUNT/MAX 查询判断变化，全量加载移到 io 线程，筛选/搜索只重渲染内存列表，`recoverExternalActions` 也移出主线程。③edge-to-edge：`Ui.edgeToEdge/padForInsets` 覆盖主界面、审计、任务详情、记忆库、任务中心、模型页，替换写死的状态栏内边距，并处理 IME。④迁移保护：`data_extraction_rules.xml` 排除数据库/偏好/文件；无法解密时设置页出现显式「重置本地数据库」入口。⑤单条坏数据不再让整个列表消失，跳过计数进入诊断导出。收据 [p1_fixes_20261107](../artifacts/agent_os/next_stage/p1_fixes_20261107.json)；宿主 88 项测试、设备 48/10/20 全过。
- 2026-11-06：**P0-1～P0-5 修复**——①审计链：删除任务改为追加 `task_deleted` 事件（不再删审计行），导入的审计行接入本地链并锚定，移除读取时自动重签名的 `ensureAnchors`（它让有 DB 写权限者可重置锚定），锚点状态（count+head）改为存放在 DB 之外、用设备密钥 MAC 保护；旧库升级路径为审计页上的**一次性显式重建锚点**按钮，绝不自动重签。②记忆版本：编辑/删除/导入都写 `memory_versions`，导出遇到无版本记录改为写 `sync_export_skipped_unversioned:N` 审计事件。③迁移：暴露 `currentSchemaVersion()`，设备断言改用常量，新增 `test_migration_chain.py` 校验每个版本都有升级分支。④`SubstrateService` 加 `BIND_SUBSTRATE`（dangerous，用户授权），SDK 与 demo agent 同步更新。⑤导出时旋转丢口令改为重新弹口令并续写到原 URI。设备验证：删任务后审计页仍显示「10 条事件链完整，10 个链头已锚定」；设备套件 48/10/20 全过；宿主 88 项测试。收据 [p0_fixes_20261106](../artifacts/agent_os/next_stage/p0_fixes_20261106.json)。
- 2026-11-06：**全项目复审**——四个并行只读审计（安全与密码学 / Android 平台 / 测试与正确性 / 文档与发布）+ Lead 逐条复核，产出 [audit_20261106](audit_20261106.md)。五条 P0：①删除任务或导入档案会删除审计行、不断链，导致防篡改校验永久变红；②`ensureAnchors` 会为被改写的审计行重新签名，锚定可被重置；③记忆编辑/删除/导入不写 `memory_versions`，同步会丢改动或回滚旧内容；④v1→13 迁移链零测试、设备断言写死 v6；⑤`SubstrateService` 导出且无权限。另记录 12 条「未知的未知」，包括同步身份只用明文种子、配对码从未被校验、无障碍文本进 logcat、设备 harness 以 logcat 子串判定 PASS 等。
- 2026-11-04：**口令离线保存成为明确步骤**——新增 [signing_custody_checklist](signing_custody_checklist.md)（三样物件、一次性动作、季度演练、触发重做条件）与 `scripts/signing_custody_card.py`：从档案生成**不含机密**的恢复卡（档案名 + SHA-256 + Keychain 项名 + 演练命令 + 验证日志 + 口令丢失处置）。卡片要求手写「口令放在哪里」，明确要求离线介质且不与档案同处。加 5 项宿主测试（含“卡片不得包含档案载荷”）。`production_signing_decision.md` 第 7 节的「无离线恢复说明」风险改为「口令离线副本只能由持有人自查」。
- 2026-11-04：**外部副本恢复演练通过**——新增 `scripts/recover_signing_archive.py`（认证 → 解 keystore → keytool 指纹 → apksigner 签测试 APK → 比对 → 清理）与 5 项宿主测试。对 `~/Documents/traceweave私钥/` 里的副本实跑：两把钥匙均恢复，`agent-os-rotation-20261025` = `9effee32…`、`traceform` = `e4bd7ecd…`，签名验签一致，`verified: true`，临时材料已删除。过程中发现档案实际是 **JSON + base64 承载 keystore**（此前按 tar 处理导致 `invalid header`），以及 `keytool` 指纹需去冒号归一化。收据 [signing_recovery_drill_20261104](../artifacts/agent_os/next_stage/signing_recovery_drill_20261104.json)。
- 2026-11-04：**签名材料保管清理**——核对 `~/Desktop` 的两份 `.edgea` 与 `local_device_archives/` 副本的 SHA-256 完全一致后，用户完成本机之外备份并删除桌面拷贝：`signing-backup-3ab8918d…`（8.5 KB，含 Agent OS `9effee32…` 与 Edge `e4bd7ecd…` 两把钥匙）与 `edge-backup-bf543cc6…`（2.6 GB，Edge 数据快照）。保管现状、仍存风险（Keychain 口令单点、外部副本无自动校验、轮换与第二设备恢复未演练）写入 [production_signing_decision](production_signing_decision.md) 第 7 节。
- 2026-11-04：**v0.1.3 公开发布**——<https://github.com/haeliotang/traceweave/releases/tag/v0.1.3>，6 个资产。匿名下载校验：HTTP 200、3,937,388 字节、SHA-256 `2fc6044c…`，与仓库内 `SHA256SUMS` 一致；发布列表为 v0.1.3 / v0.1.2 / v0.1.1 / v0.1.0 四条正式版本，`CHANGELOG.md` 已把 Unreleased 归并进 0.1.3。
- 2026-11-04：**胶囊跟随深浅色 + 0.1.3**——新增 `AgentFloatingService.onConfigurationChanged()` → `rebuildForCurrentTheme()`：拆除并重建悬浮视图，保留展开状态与拖拽坐标，再刷新文案。设备实测：胶囊展开时切换系统深色，卡片原地变深（无需隐藏再显示），切回浅色同样恢复。随后出 **0.1.3 / versionCode 4**：preflight `ok`、烟雾 `ok`、设备套件 48/10/20 全过、草稿发布 6 个资产 `verify_github_release: ok`（**尚未公开**）。
- 2026-11-04：**悬浮胶囊贴合主界面**——此前是深海军蓝 + 青色发光描边 + 蓝色按钮，与浅色单色系界面脱节。现改为：收起态为卡片色的圆形按钮（1dp 描边、墨色标记、4dp 阴影、保留绿色状态点）；展开态为 18dp 圆角卡片（1dp 描边、8dp 阴影、墨色标题、静音色「收起」）；操作行三枚次级按钮 + 一枚实心主按钮「主系统」，高度 40dp；波形条改为圆角浅灰。深色模式下主按钮反转为近白底墨字，避免深底深按钮。设备实测三种状态（收起/浅色展开/深色展开）截图见收据。已知限制：胶囊沿用创建时的主题，运行中切换系统深浅色需重新显示才会生效。
- 2026-11-03：**首次无门控 CI 通过**——提交 `9cde831` 触发的托管运行三 job 全绿（rust-core / sync-transport / android-host），运行 <https://github.com/haeliotang/traceweave/actions/runs/41690901787>；此前连续 5 次 push（含 v0.1.2 发布）都被 `[ci]` 门控跳过。收据 [ci_unguarded_20261103](../artifacts/agent_os/next_stage/ci_unguarded_20261103.json)。
- 2026-11-03：**CI 门控移除 + 变更日志 + 两处文案测试**——①删除工作流里三处 `[ci]` 门控（那是私有仓库省额度时代的产物，公开后免费额度已回归），push 与 PR 都跑全量作业；`test_ci_workflow` 改为断言「不得再有门控」并在 `test_doc_links` 之外新增对 push/pull_request/workflow_dispatch 三触发的检查。②新增 `CHANGELOG.md`，按 0.1.0 / 0.1.1 / 0.1.2 与 Unreleased 记录，中英 README 顶部加链接。③新增 `test_audit_text.py` 与 `test_step_text.py`：覆盖中英文事件文案、参数渲染、参数去空格、未知事件回退，以及 `step.status.*` 目录键必须与 `ExecutionPlan` 状态常量完全一致（防止改名后 UI 退回裸标识符）。为让宿主测试可编译，`T`/`AuditText`/`StepText` 改为 public，`StepText.status` 去掉对 `ExecutionPlan` 的编译期依赖。宿主测试 74 项全绿。
- 2026-11-03：**未插电功耗采样（三次窗口）**——切到无线 adb 后拔线，固定屏幕亮度 200/255、关闭自动亮度、停掉应用、每 60 秒唤醒防止 Wi-Fi 休眠，用系统电荷计做三次 10 分钟采样：自动同步开 143.7 mAh/h、关 95.7 mAh/h、关（重复）227.4 mAh/h。**同样设定下两次「关」相差 2.4 倍**，据此判定 10 分钟窗口无法把自动同步开关的影响与运行间噪声分开（任务每小时最多一次、无对端时立即退出）。结论与限制写入 [power_measurement](power_measurement_2026-10-31.md)，收据 [power_windows_20261103](../artifacts/agent_os/next_stage/power_windows_20261103.json)。
- 2026-11-03：**v0.1.2 公开发布**——<https://github.com/haeliotang/traceweave/releases/tag/v0.1.2>，6 个资产。匿名下载校验：HTTP 200、3,937,388 字节、SHA-256 `599bd582…`，与仓库内 `SHA256SUMS` 一致；`SHA256SUMS` 与发布页均可匿名获取（200）。发布列表现为 v0.1.2 / v0.1.1 / v0.1.0 三条正式版本。
- 2026-11-03：**崩溃历史并入诊断导出 + 0.1.2 候选包**——`buildDiagnostics()` 新增 `crash_history` 数组（时间/类型/消息，最近 20 条）；真机验证：导出 JSON 含 `crash_history: []`（无崩溃）与两条示例记录（临时 debuggable 构建种子后导出，验证完即删除并恢复正式版）。版本升到 **0.1.2 / versionCode 3**：preflight `ok`、打包 3,937,388 字节、烟雾 `ok`、设备套件 48/10/20 全过，`v0.1.2` 草稿发布已建，`verify_github_release: ok`（**尚未公开**）。
- 2026-11-03：**A1–A4 全部落地**——①**A1 模型评测**：把探针从旧 96 token 上限改为目录预算（256），重跑 50 题得到**与旧轮完全相同的 26/50**（英文 9/10、中文 6/10、算术 9/10、严格 JSON 0/10、清单 2/10，中位 2.84 s），结论是此前失败**与 token 上限无关**，是代码围栏与指令遵循问题；过程中修掉两处陈旧：探针仍加载改名前的 `libtraceform_local_model.so`、探针包 versionCode 低于已装版本导致静默安装失败。②**A2 深色输入弹窗**：新增 `Ui.input()`，云端配置与两处口令弹窗改用主题化输入框并套用 `Ui.themeDialog`。③**A3 后台自动同步**：在真机确认 JobScheduler 任务（#4711）已调度、强制运行日志为 `auto_sync skipped: no paired device`、审计显示「后台同步跳过：no paired device」；新增设置页「后台同步上次结果」并把原因保留在审计行里。④**A4 崩溃历史**：`CrashLog` 保留最近 20 条，抽出纯逻辑 `CrashHistory` 并加宿主测试；诊断页新增「崩溃历史（N）」列表弹窗。收据 [a_items_20261103](../artifacts/agent_os/next_stage/a_items_20261103.json)。宿主 70 项测试与设备 48/10/20 全过。
- 2026-11-01：**v0.1.1 公开发布**——<https://github.com/haeliotang/traceweave/releases/tag/v0.1.1>，6 个资产。匿名下载校验：HTTP 200、3,937,388 字节、SHA-256 `ad461d79…`，与仓库内 `SHA256SUMS` 一致；发布列表现为 v0.1.1 / v0.1.0 两条正式版本，均非草稿。
- 2026-11-01：**新图标真机确认**——应用抽屉截图显示新标记已生效：白底圆形图标、三条轨迹汇成一条主线，与源 SVG 一致。0.1.1 产物验证通过：烟雾测试 `ok: true`（version 0.1.1），设备套件 48/10/20 全绿。截图 [launcher_icon_20261101](../artifacts/agent_os/next_stage/ui/launcher_icon_20261101.png)。
- 2026-11-01：**更换应用图标**——用 `traceweave-mono.svg`（三条轨迹汇成一条主线）重做自适应图标：前景矢量按原路径重绘（`strokeWidth 21`、圆头），缩放到安全区（标记宽约 51dp），背景色从深色 `#0B1220` 改为浅色 `#F8FAFC` 并把颜色资源从 `traceform_launcher_background` 改名为 `traceweave_launcher_background`。因 **v0.1.0 已公开发布、产物不应替换**，本次升到 **0.1.1 / versionCode 2**：preflight 通过、宿主测试全绿、APK 装到真机（`versionName=0.1.1`），并新建 `v0.1.1` 草稿发布。
- 2026-11-01：**v0.1.0 正式公开发布**——`gh release edit v0.1.0 --draft=false`，发布页 <https://github.com/haeliotang/traceweave/releases/tag/v0.1.0>，6 个资产。公开后匿名下载 APK 校验：HTTP 200、3,937,388 字节、SHA-256 `eb9da1c4…`，与仓库内 `SHA256SUMS` 完全一致；`SHA256SUMS` 与发布页同样可匿名获取（200）。
- 2026-11-01：**发布产物最终验证**——tag `v0.1.0` 前移到 `34ca231`（与 HEAD、远端 main 一致），重跑 preflight 与打包，草稿 6 个资产刷新，`verify_github_release: ok`；APK `eb9da1c4…` 与 `SHA256SUMS` 自洽。真机验证：安装该产物后烟雾测试 `ok: true`，设备套件 48/10/20 全过。过程中修掉烟雾脚本最后一处语言耦合（`composer` 标记只匹配英文，应用处于中文时误报失败，现中英双匹配）。收据 [smoke_release_0_1_0_20261101](../artifacts/agent_os/next_stage/smoke_release_0_1_0_20261101.json)。
- 2026-11-01：**修正许可声明矛盾**——中英 README 的治理段此前写「All rights reserved」，与仓库根部的 Apache-2.0 相冲突。现统一为：代码以 Apache License 2.0 授权，仅保留「Traceweave」名称与标识的商标权，避免读者误以为源码不可用。
- 2026-11-01：**解锁后补跑设备验证**——设备套件全绿（RUN_SUITE 48 / TASK_CENTER 10 / RUN_DOCUMENTS 20）；对**草稿发布里的真实 APK** 跑烟雾测试，发现烟雾脚本的三处标记已过时（`JAVA FALLBACK` 状态条与旧磁贴名在界面重构后不存在），更新为 `AI tasks` + `Local Planner` 后 `ok: true`。收据 [smoke_release_0_1_0_20261101](../artifacts/agent_os/next_stage/smoke_release_0_1_0_20261101.json)。
- 2026-11-01：**托管 CI 首次跑通**——仓库转公开后 Actions 免费额度恢复，`workflow_dispatch` 触发首轮，暴露并修掉三个只在 CI 环境出现的问题：①工作流仍指向改名前的 `libtraceform_local_model.so`（应为 `libtraceweave_local_model.so`）；②`legacy-0.6.14-memory.taos` 被 `*.taos` 规则忽略、从未入库，CI 上 `LegacyArchiveFixtureTest` 找不到夹具；③一处文档链接指向构建产物 `.so`。修复后第三次运行 **三个 job 全绿**（rust-core / sync-transport / android-host）。随后按新 HEAD 重打 `v0.1.0` 标签并刷新草稿资产，`verify_github_release: ok`。手机处于锁屏状态，设备套件待解锁后补跑。
- 2026-11-01：**公开仓库**——`gh repo edit --visibility public` 完成切换。公开前的最后一次扫描把设备测试里那个像真密钥的合成样例（`sk-9876543210…`）改成 `sk-TEST…`，既仍然命中脱敏正则 `sk-[a-zA-Z0-9_\-]{16,}`，又不会被当成泄露。宿主测试 69 项全过；设备套件因手机锁屏未能复跑，解锁后补验。
- 2026-11-01：**二次重写 + 候选包重建**——发现自己在里程碑里写的说明句仍含本机用户名字面量（2 个提交），用 `filter-repo --replace-text` 再清理一次，全部提交检索已为 0；删除并按新 HEAD 重打 `v0.1.0`，重跑 preflight（`ok: true`）、重新打包（3,937,388 字节）并重建草稿发布（6 个资产，`verify_github_release: ok`）。历史备份 bundle 在确认远端与本地一致后删除。
- 2026-10-31：**重写历史**——用 `git filter-repo` 从全部 462 个提交中移除三份内部策略文档，并用 `--replace-text` 把本机绝对路径链接替换为“内部文档，未随仓库发布”。操作前先做了完整备份（bundle 28 MB）。验证：`git log --all --name-only` 中已无这三份文档，对全部提交检索本机绝对路径无命中。随后删除并按新 HEAD 重新打 `v0.1.0` 标签、重建草稿发布（6 个资产，校验 `ok: true`）。**注意**：所有提交哈希已改变，任何旧克隆必须重新克隆。
- 2026-10-31：**公开前清理**——①移除 8 个文档里的 `（内部文档，未随仓库发布）/…` 个人路径与内部 UUID，改为“内部方案文档，未随仓库发布”；②三份内部策略文档（`MODULAR_ROADMAP_…`、`deep_analysis_agent_os_direction`、`path2_personal_agent_substrate_plan`）移出仓库到未跟踪的 `local_private_metadata/internal_plans/`，只保留本地；③`artifacts/agent_os/README.md` 声明目录内全部为合成数据，不含个人内容或凭据；④中英 README 首屏加入「原型，非生产软件」声明；⑤新增 `.github/ISSUE_TEMPLATE`：缺陷模板（要求设备/版本/复现步骤、禁止贴个人数据）、功能模板（要求陈述取舍）、以及指向 `SECURITY.md` 的安全披露入口。**仓库仍为私有**，公开待下次决定。
- 2026-10-31：**页面chrome统一 + README 换图 + 候选包重建**——审计页与记忆库页统一状态栏避让与 48dp、次级/主按钮样式（导出诊断为主按钮）；用 0.1.0 真机新图替换 README 中英两版的六张展示图（首页浅/深、任务详情、记忆库、审计、模型页）；从 HEAD 重新跑 preflight 并重建 0.1.0 草稿资产，`verify_github_release` 校验通过，**仍未公开**。
- 2026-10-31：**档案携带审计链头**——导出时写入 `auditHead`/`auditCount`，导入时用 `ArchiveAudit` 在档案内的审计行上重算链并比对，不一致直接拒绝；导出成功后界面显示链头前 16 位，提示用户存到本机之外。**真实验证**：设备导出 4706 字节档案，离线解密得 `auditCount=14`、`auditHead=dba7c8b7…`，重算一致；改动其中一条事件后不再匹配。边界如实记录：链头在档案内部，能改行的人也能改链头，真正的保障来自用户把链头另存他处。宿主测试与设备回归 48/10/20 全过。收据 [archive_audit_head_20261031](../artifacts/agent_os/next_stage/ui/archive_audit_head_20261031.json)。
- 2026-10-31：**审计链头外部锚定**——新增 `audit_anchors` 表（schema 12→13），每次追加审计时用 **AndroidKeyStore 中不可导出的 HMAC-SHA256 密钥**对 `idx|hash|时间` 签名；升级前已有的行在首次校验时补锚（`ensureAnchors`）。审计页显示「防篡改校验：14 条事件链完整；14 个链头已用设备密钥锚定」。**踩到并修掉两个坑**：①第一版用 `getEncoded()` 导出 Keystore 密钥，而非导出密钥按设计返回 null，导致锚点从未写入——改为直接用 Key 对象签名；②已升到 13 的库不会再跑回填，改为校验时惰性补锚。边界如实记录：这是**设备密钥锚定**，不是第三方时间戳；截断尾部仍会作为更短的合法链通过。宿主测试与设备回归 48/10/20 全过。收据 [audit_anchor_20261031](../artifacts/agent_os/next_stage/ui/audit_anchor_20261031.json)。
- 2026-10-31：**审计防篡改 + 界面统一**——①审计表加入哈希链（schema 11→12）：每行提交 `sha256(前一行哈希|id|任务|时间|事件)`，迁移时按 rowid 重封既有行；审计页显示「防篡改校验：N 条事件链完整」，不一致时报出第一处；新增 `test_audit_chain.py` 覆盖“完整/被改/被截断/整链重封”四种情形，并明确记录**篡改可见但不防篡改**的边界。②设置改为全高面板；③按钮配色统一：紫色保存按钮与蓝色操作按钮改为墨色/中性次级样式，只保留停止录音的红色。设备验证：校验行显示 9 条链完整，记忆库按钮无紫色。宿主测试与设备回归 48/10/20 全过。收据 [audit_chain_palette_20261031](../artifacts/agent_os/next_stage/ui/audit_chain_palette_20261031.json)。
- 2026-10-31：**状态与事件本地化 + 记忆全类型筛选**——①步骤状态经目录渲染（`待处理/等待授权/已完成` 或 `Pending/Awaiting grant/Done`）；②审计标识符在中英下都显示成人话（`Task started`、`Plan generated (2 steps)`、`Capability denied: …`），审计页与详情页共用 `AuditText`；③记忆库下拉增加「全部类型」并按所选类型过滤，保存时索引相应偏移。过程中棘轮测试拒绝了第一版（把译文直接写在辅助类里），于是把文案移入目录——正是这条规则该起的作用。宿主测试与设备回归 48/10/20 全过。收据 [localised_status_audit_memory_20261031](../artifacts/agent_os/next_stage/ui/localised_status_audit_memory_20261031.json)。
- 2026-10-31：**回归刷新 + 导入进度 + 审计筛选**——①`MainActivity.onResume` 同时刷新任务与记忆，从详情页/记忆页返回立即反映变化；②模型导入显示进度条与「已导入 X / Y MB（Z%）」，由计数流驱动，结束即隐藏；③审计页加分类筛选（全部/任务/记忆/同步）、事件与任务 ID 搜索、以及“显示 N 条”。**另修用户报告的问题**：英文界面下详情页步骤标题仍是中文——计划的标题按创建时语言存库，现由共享的 `StepText` 在渲染时翻译内置措辞（主界面与详情页共用）。宿主测试在刷新硬编码基线后通过（`StepText` 承载匹配词）；设备回归 48/10/20 全过。收据 [resume_progress_audit_20261031](../artifacts/agent_os/next_stage/ui/resume_progress_audit_20261031.json)。
- 2026-10-31：**详情页可操作与实时刷新 + 模型下载入口**——①详情页增加开始/暂停/继续/重试、取消、删除；开始时走 `AgentScheduler`，其他状态变更取消 Job。②详情页每 1.5 秒轮询，仅当状态/步骤/时间戳变化时重绘（设备验证：点开始后标题变为“Scheduled / active”，操作行切换为暂停+删除，审计追加 `status_active`）。③模型页每个受支持模型加「打开下载页」，跳转 Hugging Face 搜索页而非伪造具体文件地址。宿主测试与设备回归 48/10/20 全过。收据 [detail_actions_downloads_20261031](../artifacts/agent_os/next_stage/ui/detail_actions_downloads_20261031.json)。
- 2026-10-31：**模型页引导 + 任务详情页**——①模型页新增「首次安装：三步」与「受支持的模型」列表（名称、体积、校验说明），无模型时显示、装好即隐藏；按钮统一 48dp，唯一主按钮「选择模型文件」为实心，体积按十进制 GB 显示以与宣传口径一致。②新增 `TaskDetailActivity`：点任务标题进入，展示状态与时间、进度、每步的状态/能力/观察，以及**本任务审计**（格式化为 `MM-dd HH:mm:ss · 事件`，此前是裸 id 串）。设备验证：前台 Activity 为 `.TaskDetailActivity`，审计行显示为时间+事件。宿主测试与设备回归 48/10/20 全过。收据 [model_guide_and_detail_20261031](../artifacts/agent_os/next_stage/ui/model_guide_and_detail_20261031.json)。
- 2026-10-31：**主界面清理 + 任务筛选**——删除记忆库迁走后遗留的死代码（9 个方法、7 个字段，MainActivity 从 ~2500 行降到 2408 行，`refreshMemories` 改为只刷新摘要与首启状态）；任务列表新增**状态筛选**（全部/进行中/待授权/已结束）与**标题搜索**，筛选态下显示“没有匹配的任务”，不显示首启引导。设备验证：新建 `FilterDemoTask` 在“全部”可见，切到“已结束”后消失并显示无匹配。宿主测试与设备回归 48/10/20 全过。收据 [task_filters_20261031](../artifacts/agent_os/next_stage/ui/task_filters_20261031.json)。
- 2026-10-31：**结构三项**——①记忆库从弹窗改为全屏页 `MemoryVaultActivity`（状态栏避让、关闭按钮、类型选择、搜索、新增、待定入口、分组列表，点击进详情）；为复用它把 `MemoryDetailPanel` 对 `MainActivity` 的依赖抽成 `MemoryHost` 接口，两个界面各自实现；②执行计划里**当前步骤高亮**（ACTIVE 或 WAITING_FOR_USER 时给该行加底色）；③首页只保留「本地规划」「环境感知」两张卡，硬件/守护进程/加密归档/视觉移入诊断面板，诊断开关同时控制徽章与卡片。设备验证：`topResumedActivity` 为 `.MemoryVaultActivity`，首页只剩两张主卡；宿主测试与设备回归 48/10/20 全过。收据 [structure_batch_20261031](../artifacts/agent_os/next_stage/ui/structure_batch_20261031.json)。
- 2026-10-31：**四项打磨落地**——①任务卡改为摘要优先：标题/徽章/一行进度常显，时间、进度条、执行行、计划树、按钮与高级控制都收进 Details；②状态文案可行动（“尚未安装模型 · 点击安装”“此版本未启用 · 点击查看说明”）；③首启引导卡「从这里开始」只在无任务且无记忆时出现，一旦有数据即消失；④记忆库按类型分组显示数量、搜索词高亮，并把**整词匹配改成子串匹配**（`Check` 现在能找到 `GroupingCheckFact`，此前返回空）。期间修掉一个自己引入的问题：引导卡在新增记忆后没有消失，因为可见性只由任务列触发，现改为两个列表都会刷新。设备回归 48/10/20 全过。收据 [polish_batch_20261031](../artifacts/agent_os/next_stage/ui/polish_batch_20261031.json)。
- 2026-10-31：**任务执行反馈**——任务卡新增横向进度条（完成时绿色、执行中 slate），并为 ACTIVE 任务增加一行「正在执行第 N/M 步：标题 · 已用 Xs」，由既有的每秒刷新驱动。完成态已在设备上截图为证；**执行中的那一行没能截到**——本地两步都在一秒内跑完，自动化抓不住 ACTIVE 窗口，这一点如实记录。设备回归 RUN_SUITE 48 / TASK_CENTER 10 / RUN_DOCUMENTS 20 全过。收据 [task_feedback_20261031](../artifacts/agent_os/next_stage/ui/task_feedback_20261031.json)。
- 2026-10-31：**任务卡收敛**——展开任务卡原本会露出 `Grant Demo Note`/`Read Demo Note`/`Revoke …`/`Select Cross-App Source` 等一长排能力行，读起来像调试开关。改为收进「高级能力控制 ▸」默认折叠；卡片只保留 `Start`、`Review selected task memories`、执行计划、`Cancel`、`Delete`。步骤内的 `Pre-grant` 保留可见，因为不授权步骤跑不起来。设备验证：折叠态与展开态均符合预期。收据 [advanced_controls_20261031](../artifacts/agent_os/next_stage/ui/advanced_controls_20261031.json)。
- 2026-10-31：**README 截图与中文版**——用 0.1.0 真机截图替换旧的占位图（首页浅色/深色、任务与执行计划、记忆库、审计日志、设置六张，存 `docs/assets/screen_*.png`），并修掉 README 里指向不存在的 `traceweave_os_handheld_dashboard_en.png` 的坏链；新增 [README.zh-CN.md](../README.zh-CN.md) 中文版，两份互相链接、结构对齐；顺手更正两处已过时的说法（后台同步、Edge 签名身份与集成状态）。
- 2026-10-31：**单色系与标题**——首页六张卡片与底部三个入口统一到同一 slate 色（`Ui.cardAccent` 按主题取色），不再用六种颜色竞争注意力；标题去掉「原型」，键改为 `ui.app_title`（品牌名中英同形，加入目录的“同形允许表”）。浅色/深色各截一张确认。收据 [ui_mono_20261031](../artifacts/agent_os/next_stage/ui/ui_mono_20261031.json)。
- 2026-10-31：**UI 三批优化（P0/P1/P2）**——P0：触控目标统一到 48dp（语言切换、提交、四个次级按钮、底部三个入口、输入框），把 `JAVA FALLBACK`/`DAEMON DISABLED`/`PIXEL 6A` 收进「诊断」折叠区，空态加「新建第一个任务」并提供聚焦输入框的动作；P1：只保留「提交并规划」为实心主按钮、四个次级操作改描边样式、卡片正文 10sp→12sp、末尾补「状态」卡片消除大片留白；P2：语言按钮显示目标语言（中文界面显示「英文」）、六张卡片都有动作（感知弹面板、规划进模型页、守护进程解释、归档报计数）、首页直接显示记忆/任务数与已配对设备数。首版深色截图暴露出白底次级按钮与深底深字，改为经 `Ui.body/secondaryBg/secondaryFg` 取色并让输入框跟随主题。验证：设备回归 RUN_SUITE 48 / TASK_CENTER 10 / RUN_DOCUMENTS 20 / VERIFY_DOCUMENT_RESTART 8 全过。收据 [ui_p012_20261031](../artifacts/agent_os/next_stage/ui/ui_p012_20261031.json)。
- 2026-10-31：**P0 三项收尾**——①`agent_os_release_process.md` 改写为当前事实（包名、改名=身份变更、唯一迁移路径、ArchiveCompat 保证）；②从 HEAD 重建 0.1.0 并替换草稿资产（含 Edge 构建、兼容层、导入弹窗修复），设备冒烟 `ok: true`；③新增 `test_package_consistency.py`：清单包名、旧包名残留（仅允许 `ArchiveCompat` 一处）、跨应用字符串必须落在仓库已声明的包上、清单组件必须有源码、快捷方式 intent 必须指向本应用存在的类。负向验证：把快捷方式 targetPackage 改成 `com.inceptless.edge` 该测试立即失败。收据 [p0_closeout_20261031](../artifacts/agent_os/next_stage/p0_closeout_20261031.json)。
- 2026-10-31：**改名连续性修复 + 真实旧档案迁移验证**——新增 `ArchiveCompat`（接受 `org.traceform.agentos.memory` 旧格式、把记忆来源 `traceform` 映射为 `traceweave`、把执行计划里的 `traceform.*` 能力 id 重写为 `traceweave.*`），`MemoryArchive` 改为经它判定；用**真实的 0.6.14 档案**（设备上从旧包导出、416 字节、format `org.traceform.agentos.memory`、schema 6）跑通「旧包导出 → 卸旧包 → 新包导入 → 记忆出现在库里」。过程中发现并修复一个真 bug：导入口令弹窗用了默认横向 `LinearLayout`，输入框被挤成 0 宽，用户根本没法输入。测试：`test_archive_compat.py` 两项（规则单测 + 真实档案解密校验）。收据 [migration_test_20261031](../artifacts/agent_os/migration/migration_test_20261031.json)。
- 2026-10-31：**Edge 构建链路改名并产出可安装 APK**——修好 `build_native_android.py`（jdeps 正则、原生库名 `libtraceweave.so`、打包路径、新增 `--key-alias`/`--password-env` 以便用生产密钥签名）、Edge 侧 `loadLibrary` 与副进程库名、应用名；产出 `com.inceptless.traceweave.edge` 0.2-hardened，签名指纹 `9effee32…`，已安装到设备。**同时修掉一处半途而废的改名**：`<queries>` 与两个签名权限仍写着 `com.inceptless.edge`，导致能力提供方始终不可见；证书 pin 改为生产证书（两个应用同一身份）。设备验证：设置页出现“启用可选 Traceweave Provider？”，确认后按钮变为“停用 Traceweave Provider”，跨应用 Binder 通路恢复。收据 [edge_build_20261031](../artifacts/agent_os/next_stage/edge_build_20261031.json)。
- 2026-10-31：**旧包全部卸除**——卸载 `org.traceform.agentos` 与 `org.traceform.edge`，设备上只剩 `com.inceptless.traceweave` 0.1.0；卸载后启动正常、无崩溃。同时把 `TraceweaveProvider` 与测试探针的目标包名改为 `com.inceptless.traceweave.edge`，`shortcuts.xml` 里的三段 intent 也改为新包名（此前会静默失效）。改名后的 Edge 应用尚未构建：它的 hardened 脚本需要一个同包名的可调试基线 APK。收据 [old_packages_removed_20261031](../artifacts/agent_os/next_stage/old_packages_removed_20261031.json)。
- 2026-10-31：**Traceweave 0.1.0 实机验证**——新包 `com.inceptless.traceweave` 安装、启动、首屏断言全部通过（`ok: true`），首屏显示 “Traceweave Agent OS 原型”。冒烟脚本修了一处：新装应用会先弹通知权限，导致“前台活动”判定失败；现在启动前用 `pm grant` 直接授权。收据 [traceweave_0_1_0_device_20261031](../artifacts/agent_os/next_stage/traceweave_0_1_0_device_20261031.json)。
- 2026-10-31：**修复既有失败**——`observe()` 用墙钟 `time.time()` 计算保留期，而试验记录用的是帧时间（合成时间戳）。重放 2026-10-01 的帧时，30 天保留期按真实日期（10-31）判定，`observe()` 在第一次调用就把刚被观察的试验删掉了，随后测试再调 `compact()` 得到 0 条。修复：保留期改用**数据时钟**（`timestamp(frame)`），实时运行时两者等价，回放时则确定。根 pytest **598 passed / 11 skipped / 0 failed**。
- 2026-10-31：**更名 Traceweave（应用层完成）**——包名 `com.inceptless.traceweave`，源码目录、SDK 模块、原生库（`libtraceweave_sync`、`libtraceweave_local_model`）、63 处 JNI 符号、配对与设备身份的域分隔字符串、文案键、文档与产物命名全部迁移；版本重置为 **0.1.0（versionCode 1）** 并出草稿发布 `v0.1.0`（6 个资产，校验 `ok: true`）。宿主测试 58 项通过，preflight 四步通过（升级校验因版本号重置而跳过）。**未改**：`android/` 里的 Edge 应用仍是 `org.traceform.edge`，因为它是跨应用身份（签名权限 + `knownCerts`），需要与应用层同步改名。
- 2026-10-31：CI 改为**推送默认不跑**——三个 job 加 `if: … contains(head_commit.message, '[ci]')`，只有提交信息带 `[ci]`、发起 PR 或手动 dispatch 才消耗额度；新增测试断言三处条件都在，防止改回“每次 push 都跑”。策略文档 [ci_quota_policy_2026-10-31](ci_quota_policy_2026-10-31.md)。
- 2026-10-31：**修复“运动和光照不可用”**——现象：启用感知后卡片仍显示“等待数据 / 不可用”。根因不是传感器坏了（`SENSOR_CONTEXT` 10 项、`SENSOR_LIVE_SAMPLES` 报 `samples=41 state=LowMotion`），而是 1 秒刷新循环只由诊断台按钮启动，从卡片弹窗启用时没有启动刷新，卡片停留在采样到达前的快照。修复：抽出 `startSensorRefresh()`，两条启用路径共用，停止时移除回调。修复后卡片显示“运动：低运动（窗口规则估计）／光照：35.8 Lux · 1 秒前”。收据 [sensor_refresh_fix_20261031](../artifacts/agent_os/next_stage/sensor_refresh_fix_20261031.json)。
- 2026-10-31：环境感知卡片改版——移除常驻「审核」按钮（6 个卡片里只有它有，视觉不一致），改为**点卡片弹面板**：未启用时给「启用感知」，已启用时显示实时状态并提供「保存为记忆」「停止感知」「关闭」。能力未丢，入口更自然。设备实测：首页「审核」按钮数从 1 变为 0，两种状态的弹窗按钮均符合预期，停止后卡片显示“传感器采集已关闭”。收据 [sensor_card_dialog_20261031](../artifacts/agent_os/next_stage/sensor_card_dialog_20261031.json)。
- 2026-10-31：版本推进到 **0.6.15（versionCode 24）**——静态快捷方式变更使 0.6.14 草稿产物过期，删除该草稿与标签，重新走 preflight（四步全绿）、宿主测试、候选包冒烟（`ok: true`, `0.6.15`）、打包与草稿发布 `v0.6.15`；资产校验 `ok: true`。发布说明 [release_notes_v0.6.15](release_notes_v0.6.15.md) 增加“系统入口”一节。收据 [draft_release_0_6_15](../artifacts/agent_os/next_stage/draft_release_0_6_15.json)。
- 2026-10-31：静态快捷方式第二批——新增「任务中心」，三个快捷方式全部改为指向 `MainActivity` 并由其转发（`AuditActivity`/`TaskCenterActivity` 是 `exported=false`，直接指向会被系统拒绝，实测 `am start` 报安全异常）；「新建任务」现在会滚到输入框、聚焦并弹出键盘；快捷方式标签补了英文 `values-en`。设备实测：三条 intent 分别落在 AuditActivity / TaskCenterActivity / MainActivity（输入框 `focused=true`、`mInputShown=true`）。收据 [shortcuts_v2_20261031](../artifacts/agent_os/next_stage/shortcuts_v2_20261031.json)。
- 2026-10-31：**发布包下载侧验证**——用 `gh release download v0.6.14` 取回全部资产并本地核对：`SHA256SUMS` 五个文件全部 OK，`apksigner` 签名指纹 `9effee32…a6db` 与发布说明一致。即用户可独立验证校验和与签名身份。收据 [release_download_verify_20261031](../artifacts/agent_os/next_stage/release_download_verify_20261031.json)。
- 2026-10-31：CI 回填工具（等额度恢复即用）——`ci_backfill_github.py` 按日期筛选失败运行并可选重跑（默认 dry-run），已对当前仓库 dry-run 出 5 条待补跑清单。收据 [ci_backfill_plan_20261031](../artifacts/agent_os/next_stage/ci_backfill_plan_20261031.json)。额度恢复后执行 `--apply` 即可。
- 2026-10-31：CI 覆盖发布说明——`ci_android.py` 现在会写出 `release_verification.json` 并调用 `release_notes_android.py`，使托管流水线同时验证“发布说明生成”这条链路。本地实跑输出 `Release notes generated: release_notes.md` 与 `gates: 0.6.14`。收据 [ci_notes_20261031](../artifacts/agent_os/next_stage/ci_notes_20261031.json)。
- 2026-10-31：功耗测量完成 + 发布资产校验脚本——两组同条件（未插电/亮屏/无线 adb）各 10 分钟：同步关 26 mAh（155.6 mAh/h）、同步开 26 mAh（155.4 mAh/h），差值低于计量分辨率；新增 `verify_github_release.py` 自动比对草稿发布资产与本地 `SHA256SUMS`，实跑 `ok: true`。测量后已停掉唤醒循环、恢复屏幕超时与 Doze 设置；**自动同步仍为开启**（设备锁在 PIN 界面无法点回去），已在收据中提示一键关闭。收据 [power_result_20261031](../artifacts/agent_os/next_stage/power/power_result_20261031.json)、[draft_release_verify_20261031](../artifacts/agent_os/next_stage/draft_release_verify_20261031.json)、[cleanup_20261031](../artifacts/agent_os/next_stage/power/cleanup_20261031.json)。
- 2026-10-31：功耗测量尝试（数据不可用）——改用无线 adb + 电量计数器采样：`auto-sync-off` 10 分钟 60 mAh（359 mAh/h），`auto-sync-on` 10 分钟 32 mAh（191 mAh/h）。但两组**屏幕状态不同**（前者设置页亮屏，后者 HOME 后熄屏），而屏幕是最大耗电项，因此**不能当作同步开销的结论**。运维发现：拔掉 USB 会失去 adb 通道；无线 adb 在设备进入 Doze 后断开；设备随即锁屏到 PIN 界面，脚本无法继续交互。记录 [power_measurement_attempt_20261031](../artifacts/agent_os/next_stage/power/power_measurement_attempt_20261031.json)，待用户决定用“保持解锁的两段测量”还是“手动两次读数”。
- 2026-10-31：**GitHub Releases 草稿已上线**——打标签 `v0.6.14` 并创建草稿发布，上传 6 个资产（APK、构建溯源、发布校验、清单、SHA256SUMS、发布说明）；逐个比对远端 digest 与本地 SHA256SUMS，**无不一致**。过程中发现并修复工具缺陷：`release_manifest.json` 原先在 `SHA256SUMS` 之后写入，导致自身校验和未被覆盖，现已改为先写清单再算校验和。收据 [draft_release_20261031](../artifacts/agent_os/next_stage/draft_release_20261031.json)。发布（`--draft=false`）等你确认。
- 2026-10-31：分发渠道确定（GitHub Releases）——新增 `package_release_android.py`：从 preflight 产物装配发布目录（APK、构建溯源、校验结果、清单、校验和、发布说明），并在 `preflight.json` 未通过时拒绝打包；发布说明的“变更”一节可从 git 区间自动生成。流程文档 [github_releases_2026-10-31](github_releases_2026-10-31.md)（tag → 草稿发布 → 复核 → 公开）。本地实跑：`agent_os/build/release-0.6.14/`，含 5 个文件与 SHA256SUMS。
- 2026-10-31：收尾验证——新增 `test_scripts_compile.py`（所有工具脚本编译检查），宿主测试 **55 项**通过；设备回归再跑一次全绿（48 + 10 + 20），收据 [device_regression_final_20261031](../artifacts/agent_os/next_stage/device_regression_final_20261031.json)。
- 2026-10-31：候选包冒烟脚本化——新增 `smoke_candidate_android.py`（安装 → 启动 → 断言首屏元素 → 写 JSON），实跑 `ok: true`，版本 `0.6.14`。坑：导航栏在滚动区域下方，未滚动时不进辅助功能树，断言必须选首屏可见元素。收据 [smoke_candidate_20261031](../artifacts/agent_os/next_stage/smoke_candidate_20261031.json)。
- 2026-10-31：发布候选包实机运行——把 preflight 产出的 0.6.14 候选包装到设备并启动：`MainActivity` 正常、设置页出现同步区（配对/管理/等待对端/同步现在）与“每 1 h”频率按钮，证明**通过校验的产物本身能跑、且同步运行库确实在内**。截图 ui/release_candidate_settings.png，收据 [release_candidate_run_20261031](../artifacts/agent_os/next_stage/release_candidate_run_20261031.json)。未验证：该正式包未做配对与同步。
- 2026-10-31：交互用例清单——把 149 个验证动作分成“可 headless 跑（9 个已实证）”与“必须人工点（3 个已实证失败）”两类，连同夹具依赖（合成模板、文稿任务、双包夹具、构建清单）一起写进 [interactive_validation_cases](interactive_validation_cases_2026-10-31.md)，并在发布手册里引用。
- 2026-10-31：尝试让 `VERIFY_WORKFLOW_UI` 自动化（未完成）——修了两处测试夹具问题（模板名不匹配、种子用例没建模板），修完后该用例不再报“找不到模板”，而是走到真正的断言：期望两个已完成的运行（trip A / trip B），**headless adb 跑不出来**。结论：这条用例需要交互式 UI 驱动，先不纳入自动套件，两处夹具修正保留。记录 [workflow_ui_case_20261031](../artifacts/agent_os/next_stage/workflow_ui_case_20261031.json)。
- 2026-10-31：设备回归新增文稿套件——`device_regression_android.py --suite documents` 顺序执行 `RUN_DOCUMENTS → VERIFY_DOCUMENT_RESTART → WORKFLOW_GUARD_V4`，实跑 20 + 8 + 6 项全过。顺序依赖已写进脚本注释与发布手册（后两者需要第一个用例创建的任务）。收据 [device_regression_documents_20261031](../artifacts/agent_os/next_stage/device_regression_documents_20261031.json)。
- 2026-10-31：三层验证全绿并出报告——宿主 **54 项**、设备 **48+10+20 项**、发布前检查四步（含真实 0.6.13→0.6.14 升级校验，skipped 为空）。报告 [stage_status_2026-10-31](stage_status_2026-10-31.md)、收据 [stage_report_20261031](../artifacts/agent_os/next_stage/stage_report_20261031.json)。报告同时列出这套验证**不覆盖**的部分：跨真机同步、真实局域网、端到端用户旅程、功耗、商店分发。
- 2026-10-31：设备回归脚本化——新增 `device_regression_android.py`（构建→安装→跑三个自包含案例→写 JSON），把“用错清单缺活动”“UI 用例依赖 SEED”两个坑固化进脚本；实跑 48 + 10 + 20 项全过。收据 [device_regression_20261031](../artifacts/agent_os/next_stage/device_regression_20261031.json)，发布手册新增“改文案后必须跑一次设备回归”一节。
- 2026-10-31：**运行时缺陷修复 + 静态防护**——设备回归 `RUN_SUITE` 报 `MissingFormatArgumentException`：`T.format("memory.content_preference", en, title)` 只传了 1 个参数，而模板有 2 个 `%s`。修复后补了 `test_format_arguments.py`：用括号配对解析每个 `T.format` 调用点，与双语模板的占位符数量比对。修好后设备回归 `RUN_SUITE` 48 项、`TASK_CENTER` 10 项通过。收据 [format_bug_20261031](../artifacts/agent_os/next_stage/format_bug_20261031.json)。
- 2026-10-31：文案迁移第八批——`MainActivity` 的归档导出/导入、能力读取、删除任务、感知开关等 38 处迁入 `T`，文件内 54 → **19**，总体基线 119 → **84**。英文界面实测：`Export encrypted archive?` → `Archive will contain 5 memories, 2 tasks and 0 deletion markers.` → `Encrypted export` / `New archive passphrase` 全部为英文。
- 2026-10-31：文案迁移第七批——`MainActivity` 的任务卡与空态文案 8 处迁入 `T`；同时删掉两个**没人调用的死函数**（`memoryKindLabel`/`statusLabel`，共 12 处中文），基线 140 → **119**，`MainActivity` 95 → 54。删代码前已用 `grep` 确认全仓库无调用点。
- 2026-10-31：文案迁移第六批——`MainActivity` 的语音/VAD 状态、麦克风与通知权限提示、导入导出取消提示共 18 处迁入 `T`（`voice.*`、`notify.*`、`archive.*`），文件内 95 → **75**，总体基线 158 → **140**。修编译时踩到一处 `String.format` 包裹 `T.format` 的括号残留，已清理。
- 2026-10-31：文案迁移第五批——`LocalSlmEngine` 的步骤标题/描述与“本地规则整理”报告模板迁入 `T`，文件内剩 12 处（全部是意图关键词表），基线 177 → **158**。判断：关键词表属于输入识别、代码注释属于说明，都不该翻译，因此保留并在文档里写明。
- 2026-10-31：文案迁移第四批——`SemanticRulePlanner` 的 8 个步骤标题/描述与合成报告模板迁入 `T`（`plan` 增加 `en` 重载），文件内只剩 7 处（关键词表），基线 198 → **177**。设备上中英两种界面都核对过：中文显示“读取 Traceweave 本机历史摘要”，英文显示 “Read Local Note” 等。
- 2026-10-31：文案迁移第三批——`AgentFloatingService`（悬浮窗按钮、JIT 提示、音频/视觉错误文案）从 20 处降到 **3 处**（剩余为中文输入匹配与一处条件串），基线 215 → **198**；设备冒烟正常。
- 2026-10-31：文案迁移第二批——`MemoryConsolidator` 生成的记忆正文（日程/偏好/工作流模板）改由 `T.format` 提供，`extractItems` 增加 `en` 参数（内部调用保持中文默认），宿主测试仍全绿；基线 223 → **215**，`CapabilityBroker` 剩 9、`MemoryConsolidator` 剩 2（中文关键词匹配，属于输入识别，不应翻译）。设备冒烟：记忆可正常新增。
- 2026-10-31：硬编码文案“棘轮”测试——扫描 `agent_os/android/src/.../*.java` 里含中文的字面量（排除 `T.java` 与注释），基线冻结 21 个文件、233 处；任何文件增加新中文硬编码或出现新文件都会让测试失败（已用临时插入验证会真的失败）。目的是止血，不强制一次性重构。基线 `agent_os/tests/data/hardcoded_cjk_baseline.json`。
- 2026-10-31：待定版本批量入口——记忆面板新增“待定版本（N）”按钮，列出所有含冲突候选的记忆，点一条直接进入该记忆的冲突选择弹窗（实测 3 条记忆、每条 2 个待定版本，选择后进入“冲突版本”弹窗）。截图 ui/pending_versions_list.png。
- 2026-10-31：记忆列表显示待定版本数——每条记忆的时间戳后追加“N 待定”（有冲突候选时），设备上显示 `10-31 · 2 待定`，不必点开详情就能看到哪些记忆存在分歧。截图 ui/vault_pending_badge.png。
- 2026-10-31：同步结果改成可读文案——`SyncResultText.describe` 把 `ok:1 / paired / no response / skipped / error` 映射为中英双语短句；设备上列表显示“已同步 · 1 条变更”“已配对，尚未同步”。宿主测试覆盖 6 种输入（含空串）。截图 ui/pairing_list_friendly.png。
- 2026-10-31：设备列表显示上次同步——“管理设备”每项现在带 `时间 · 结果`（实测 `2026/10/31 18:00 · ok:1` 与 `18:02 · paired`），未同步过的显示“尚未同步”。截图 ui/pairing_list_last_sync.png。
- 2026-10-31：配对后记住地址 + 目标选择——配对确认时把用过的地址写成 `/ip4/.../tcp/47960` 游标（设备实测出现 `peer-5e4cca35… /ip4/127.0.0.1/tcp/47960 paired`）；后台任务不再“取第一个配对”，改为选**最近同步过**的设备（`AutoSyncPolicy.pickTarget`，含空/最新/并列三种测试）。限制：同步端口按 47960 约定，未由对端通告。收据 [pair_address_memory_20261031](../artifacts/agent_os/next_stage/pair_address_memory_20261031.json)。
- 2026-10-31：自动同步支持显式地址——新增 JNI `nativeDialAddressOnce(seed, multiaddr, peer, payload)`，`AutoSync` 在游标地址是 `/ip4/...` 时走该路径，否则仍走回环端口。同步库已重新交叉编译并打包；探针复跑 `applied=1`。限制：探针用的是回环地址，**局域网分支未对真实远端验证**；发现结果尚未写入游标。收据 [auto_sync_lan_dial_20261031](../artifacts/agent_os/next_stage/auto_sync_lan_dial_20261031.json)。
- 2026-10-31：审计导出前先说明范围——点击“导出 TSV”先显示**条数与时间范围**（实测“将写入 3 条事件，时间范围 2026/10/31 17:40 → 17:43”），确认后导出文件确为 3 行。截图 ui/tsv_scope.png。至此三个数据出口（审计、诊断、加密档案）都有前置说明。
- 2026-10-31：加密导出前先说明范围——点击“加密导出”先显示**将导出的记忆/任务/删除标记条数**与迁移说明，确认后才进入口令输入；设备实测显示“档案将包含 4 条记忆、0 个任务和 0 条删除标记”。截图 ui/export_scope.png。
- 2026-10-31：诊断导出前先预览——点击“导出诊断”先显示**字段清单与崩溃摘要**，确认后才打开保存位置；设备上核对导出文件的字段与预览完全一致。截图 ui/diagnostics_preview.png。
- 2026-10-31：诊断里的崩溃信息可读——`CrashLog.summarize` 输出“异常类型 + 前 5 帧”，导出诊断里 `last_crash` 同时含 `summary` 与 `raw`。设备上用合成崩溃验证：`summary` 为 `java.lang.IllegalStateException: synthetic crash` 加两帧。收据 [diagnostics_with_crash_20261031](../artifacts/agent_os/next_stage/diagnostics_with_crash_20261031.json)。
- 2026-10-31：CI 门禁本地实跑——`ci_android.py` 用一次性签名跑完 42 项宿主测试 + 构建 + 校验，证明**门禁本身没坏，只是托管额度受阻**。收据 [ci_local_run_20261031](../artifacts/agent_os/next_stage/ci_local_run_20261031.json)。另加 `test_ci_workflow.py`：工作流里的 llama.cpp 固定提交必须与 `build_experimental_model_runtime.py` 一致。
- 2026-10-31：功耗测量工具就绪——新增 `measure_power_android.py`（采样电量/温度、充电时拒绝运行、输出 mAh/h 与温度区间）与宿主测试；当前设备在充电，等待一次未插电采样。协议见 [power_measurement](power_measurement_2026-10-31.md)。
- 2026-10-31：静态快捷方式**人工验证通过**——长按桌面图标出现“查看本机审计日志”“从系统入口新建任务”，点击前者打开 `.AuditActivity`。之前看不到是因为设备上装的是**旧的生产包**（早于清单改动）；换成本轮 preflight 构建的候选包后正常。截图 ui/shortcuts_menu.png，收据已更新。
- 2026-10-31：静态快捷方式（零权限）——清单声明 `android.app.shortcuts`，提供“审计日志”和“新建任务”两个入口；APK 内已确认 meta-data 与 `xml/shortcuts` 资源存在；**未做**：桌面长按菜单的实际显示（需人工长按确认）。收据 [shortcuts_20261031](../artifacts/agent_os/next_stage/shortcuts_20261031.json)。
- 2026-10-31：自动同步频率可选——设置页新增“每 N”按钮，在 15 分钟 / 1 小时 / 6 小时之间轮换，写入 `sync_auto_interval_ms` 并立即重排任务（截图 [auto_sync_interval](../artifacts/agent_os/next_stage/ui/auto_sync_interval.png)）。
- 2026-10-31：重复与截断边界——grammar 组连续三次 10/10，中位耗时 9.9 / 13.2 / 13.6 秒（累积上升 37%，与发热或负载一致，不能当受控基准）；截断测试显示预算 16 时对象被截断为**非法 JSON**（停在 `"total": `），32 及以上完整解析，说明截断可被解析检查发现。收据 [json_truncation_20261031](../artifacts/agent_os/next_stage/json_truncation_20261031.json)、[json3_512_run3](../artifacts/agent_os/next_stage/json3_512_run3_20261031.json)。
- 2026-10-31：未见用例（12 条，含嵌套对象与复制提示值）——有 schema 提示 **12/12**、无 schema 提示 **12/12**；说明只要 grammar 固定键，示例提示不是必要条件。过程中发现 GBNF 规则名必须是纯字母：`obj_867202238` 这类含数字的名字会让 grammar 解析失败，改名后全部通过。收据 [json5_unseen_20261031](../artifacts/agent_os/next_stage/json5_unseen_20261031.json)、[json5_plain_20261031](../artifacts/agent_os/next_stage/json5_plain_20261031.json)。
- 2026-10-31：后台同步设备验证——勾选自动同步后 `jobscheduler` 出现 `#4711 PERIODIC PERSISTED`（网络约束、约 60 分钟后执行）；强制运行记录 `sync_auto_skipped: no paired device` 并出现在审计页；取消勾选后任务从注册表移除。收据 [auto_sync_device_20261031](../artifacts/agent_os/next_stage/auto_sync_device_20261031.json)。仍未验证：真实跨设备同步、Doze 行为、电量影响。
- 2026-10-31：512 token 复跑与重复性——grammar 组两次均为 **10/10**；中位耗时 9.9 s 与 13.2 s（相差约 32%），说明单次计时只能当参考。数据 [json3_512_20261031](../artifacts/agent_os/next_stage/json3_512_20261031.json)、[json3_512_repeat](../artifacts/agent_os/next_stage/json3_512_repeat_20261031.json)。
- 2026-10-31：后台同步骨架（缺口 4 第一步）——新增 `AutoSyncPolicy`（周期下限 15 分钟）、`AutoSyncScheduler`（JobScheduler 周期任务，默认关闭）、`AutoSyncJobService`（不加载模型）、`AutoSync.runOnce`（按游标拨号、合并、写审计 `sync_auto_*`）；`AgentStore` schema 10 新增 `sync_cursor`（设备、时间、地址、端口、结果）。宿主测试覆盖周期钳制。**未做**：设置页的频率选择、发现失败回退、设备端到端验证。
- 2026-10-31：诊断导出——审计页新增“导出诊断”，输出 JSON（版本、Android、机型、任务/记忆计数、同步运行库可用性、最近 20 条事件），明确不含记忆内容或任务文本；设备实测导出成功，样例 [diagnostics_export_20261031](../artifacts/agent_os/next_stage/diagnostics_export_20261031.json)。
- 2026-10-31：内容打分——新增 `JSON4`（grammar + 512 token），形状 **10/10**，内容检查只有 **5/10** 通过；失败项：plan 复述提示里的示例、error 类型不是字符串、schedule 年份不是 2026、summary 占位句、empty 的 note 为空。收据 [json4_content_20261031](../artifacts/agent_os/next_stage/json4_content_20261031.json)。结论：grammar 只保证结构，不能当作质量证据。
- 2026-10-31：预算假设验证——把 MiniCPM 的无 grammar JSON 预算从 128 提到 512 后，成绩由 **1/10 升到 5/10**，而 128 时的失败全部是 think 块吃满窗口；“预算分配”解释成立。数据 [json2_minicpm_512_20261031](../artifacts/agent_os/next_stage/json2_minicpm_512_20261031.json)。
- 2026-10-31：GBNF 约束解码——拉取 pinned llama.cpp（`d78f40d9d`）重建运行时，JNI 包装层新增 grammar 参数（grammar + greedy 组成 sampler chain）。**同模型配对测量**（MiniCPM5-2B、同 10 例、128 token）：有 grammar **10/10**、无 grammar **1/10**；差别主要来自预算分配——无 grammar 时 9 例把 128 token 花在 `<think>` 里，根本没产出 JSON。收据 [grammar_json_20261031](../artifacts/agent_os/next_stage/grammar_json_20261031.json)、配对数据 [json2_minicpm_20261031](../artifacts/agent_os/next_stage/json2_minicpm_20261031.json)。限制：判据只看键是否存在（语法保证），内容仍会错（schedule 给出 2023 年日期），键类型不校验。
- 2026-10-31：弹窗深色（部分完成）——记忆详情与配对结果改为自绘标题/正文并套用深色背景，文字可读（[memory_detail_dark_themed](../artifacts/agent_os/next_stage/ui/memory_detail_dark_themed.png)）；修改记忆等系统文案弹窗仍保持浅色。新增 `check_a11y_android.py`：主屏 10、设置 10、审计 3、任务中心 2 个可点击语音类控件，未标注数均为 0。
- 2026-10-31：TalkBack 可启用（`com.android.talkback` 存在，服务可被系统识别），但在 TalkBack 开启后 `uiautomator` 只抓到 13 个节点、仅 3 个带标签，无法据此验证朗读；已恢复关闭。无障碍结论仍限于“控件带文本 + 触控 48dp”。
- 2026-10-31：无障碍初检——`uiautomator` 导出的主屏 10 个按钮全部带可读文本，无纯图标无标签控件；动作网格触控 48dp。深色模式下系统 AlertDialog 仍为浅色（把窗口改成深色会导致标题/正文黑底黑字，已回滚，见 [memory_detail_dark_light_dialog](../artifacts/agent_os/next_stage/ui/memory_detail_dark_light_dialog.png)）。
- 2026-10-31：深色模式第一版——`Ui.dark/background/card/text/muted/stroke` 跟随系统 `uiMode`；主屏、设置弹窗、审计页、任务中心、模型页改为深色配色，设置弹窗的按钮栏也按主题着色。设备上 `cmd uimode night yes/no` 双向验证，截图 [main_dark_zh](../artifacts/agent_os/next_stage/ui/main_dark_zh.png)、[settings_dark_zh](../artifacts/agent_os/next_stage/ui/settings_dark_zh.png)、[audit_dark_zh](../artifacts/agent_os/next_stage/ui/audit_dark_zh.png)。同时把动作网格触控高度提到 48dp、给任务中心的“⋯”补了 `contentDescription`。
- 2026-10-31：第 6 项开始——新增只读审计日志页（`AuditActivity`，入口在控制台），按时间倒序展示最近 200 条事件、可导出带时间戳的 TSV；设备上生成任务后看到 `task_created / local_rule_planning_started / plan_generated` 等真实事件，导出 5 行 TSV 并核对内容。截图 [audit_log_zh](../artifacts/agent_os/next_stage/ui/audit_log_zh.png)。
- 2026-10-31：字符串迁移收尾（第二批）——外部动作、悬浮服务、传感器上下文、记忆审核、云端失败、记忆选择、模型状态、外设服务共 73 处迁入 `T`；全应用剩余约 5 处（枚举/常量拼接）。`T` 共 522 条。
- 2026-10-31：字符串迁移收尾——九个主要界面（主屏、设置、配对、记忆、任务、文稿、工作流、模型、任务中心）的文案全部改由 `T` 提供（`T` 共 449 条），这些文件内 `en ? …` 内联三元清零；其余次要类（外部动作、悬浮服务、传感器上下文、记忆审核等）仍有 76 处，已列出待后续迁移。`T` 审计允许专有名词同形（Traceweave）。设备冒烟通过。
- 2026-10-31：字符串迁移（第五批）——新增 `T.format`，把能力授权、归档计数、任务进度等 12 处带变量的文案改成格式化键；`T` 共 429 条。设备上主屏与任务中心中英显示正常。
- 2026-10-31：字符串迁移（第四批）——任务/文稿/工作流/模型四个页面共 114 处跨行三元迁入 `T`，`T` 达 417 条；设备上英文文稿页（Verified Markdown task / Task goal / All sources）核对正常。剩余 `MainActivity` 22 处为带拼接的复杂文案。
- 2026-10-31：字符串迁移（第三批）——`MainActivity` 152 处单行三元批量迁入 `T`（共 277 条键），设备上中英主屏、任务区、底部导航逐项核对正常；剩余 30 处跨行文案留待下批。
- 2026-10-31：字符串迁移（第二批）——`SettingsPanel` 36 处、`MemoryDetailPanel` 32 处内联三元改为 `T` 键，`T` 共 125 条；设备上中英设置页均确认（“Export Archive / Pair device / Sync now / Services & extensions”）。MainActivity 仍有 189 处待迁。
- 2026-10-31：字符串迁移（第一批）——`SyncPanel` 的 19 处内联三元改为 `T` 键（新增 19 条双语），设备上中文界面确认“等待对端/同步现在/配对新设备/局域网发现”等显示正常；控制台对话框因与语音、传感器状态耦合过深，本轮未抽离。
- 2026-10-31：MainActivity 拆分（第三步）——设置页与 Traceweave/云端开关抽到 `SettingsPanel`（265 行）；MainActivity 2348 行（累计 −688，目标 2000 以内），设备冒烟确认三个分区与按钮正常。
- 2026-10-31：MainActivity 拆分（第二步）——记忆详情/编辑/删除/按来源审核抽到 `MemoryDetailPanel`（181 行）；MainActivity 2582 行（累计从 3036 降 454 行），设备冒烟确认记忆列表与详情对话框正常。
- 2026-10-31：MainActivity 拆分（第一步）——配对/同步 UI 抽到 `SyncPanel`（348 行），地址解析抽到 `AddressParser`、payload 解析抽到 `SyncActions`；MainActivity 从 3036 行降到 2737 行，设备冒烟确认设置页与配对对话框正常。
- 2026-10-31：真实文稿路径——MiniCPM 经“审核页 → 端侧模型生成”产出草稿，已剥离 `<think>` 与 ``` 围栏，保存并读回核验（55 字节，因运行时 128 token 上限被截断）；见 [model_draft_minicpm_20261031](../artifacts/agent_os/next_stage/model_draft_minicpm_20261031.json)。
- 2026-10-31：双模型接入——`LocalModelCatalog` 支持 Qwen2.5-1.5B（128 token）与 MiniCPM5-2B（256 token），导入/校验按体积+摘要匹配；生成统一剥离 `<think>` 并在校验失败时重试一次；设备上模型页显示“本机已校验：MiniCPM5-2B”。
- 2026-10-31：换模型实测——MiniCPM5-2B Q4_K_M 在设备上 **47/50**（剥离 `<think>` 后；不剥离为 0/50），对比 Qwen2.5-1.5B 的 26/50；中位延迟 14.95 s（长尾 26 s），模型 +0.5 GB。3 条 JSON 失败源于 think 块耗尽 96 token 预算。
- 2026-10-31：结构化输出层——schema 提示 + JSON 恢复 + 一次重试，10 条 JSON 用例 9/10 合法且含必需键（D2 的 0/10 是更严的内容判定，不可直接比较）；GBNF 需重建原生库，当前缺 pinned llama.cpp 检出。
- 2026-10-31：配对 UI 完成——等待对方/局域网发现/地址直连 + SAS 比对；同机双安装双方 SAS 均为 `045675`，两边配对记录 active（mDNS 同机双应用不通，改地址直连）。
- 2026-10-31：配对第 1–2 步完成——`pairing`（SAS/offer）与一次性配对话路，两进程回环同得 `683172`；mdns 发现与 UI 待做。
- 2026-10-31：配对体验设计——[pairing_discovery_design.md](pairing_discovery_design.md)（局域网发现 + SAS 确认码，替代手输长串）。
- 2026-10-31：同步库进入正式构建——`--sync-runtime` 贯穿 prepare/verify/acceptance，验证器校验包内 .so 摘要；候选包安装后设置页显示同步可用（peer id 可派生）。
- 2026-10-31：状态盘点——30 项中 28 项完成、E3 进行中、F3 待开始；54 条证据链接全部可解析；新增外部依赖与解锁清单。
- 2026-10-31：UI/UX 阶段 5 完成——`VERIFY_UI` 17 项通过（候选记忆接受/拒绝 + 真实日历交接 + 界面取消），UI 重构整体收尾。
- 2026-10-31：修复工作流运行输入不清空的问题；候选记忆接受/拒绝夹具已走通，VERIFY_UI 仍缺日历交接夹具。
- 2026-10-31：UI/UX 阶段 5——补齐工作流与任务中心夹具，VERIFY_WORKFLOW_UI（7）与 VERIFY_CENTER_UI（2）通过；RUN_SUITE 需通知权限未授予。
- 2026-10-31：UI/UX 阶段 5——补跑 RUN_SUITE 48 项、RUN_DOCUMENTS 20 项、文档重启 8 项全通过；新增[截图索引](ui_screenshots.md)。
- 2026-10-31：UI/UX 阶段 5 启动——设备回归子集通过（含重构后设置页的真实配对流程），两个夹具依赖用例记明原因。
- 2026-10-31：UI/UX 阶段 4 完成——模型页三块分区（状态/导入/操作），记忆库单行化已完成。
- 2026-10-31：UI/UX 阶段 4（记忆库）完成——单行记忆 + 详情对话框，类型下拉框不再截断。
- 2026-10-31：UI/UX 阶段 3 完成——主屏任务卡折叠为摘要 + 主操作 + 详情开关；工作流页表单化留到下一轮。
- 2026-10-31：UI/UX 阶段 3（部分）——任务中心改为单行任务列表 + ⋯ 菜单，空分组隐藏；中英截图见 ui/。
- 2026-10-31：UI/UX 阶段 2 完成——设置页改分区（数据与存档 / 同步 / 服务与扩展），说明归位，中英截图见 ui/。
- 2026-10-31：UI/UX 重构阶段 0–1 完成——`Ui`/`T` 工具层、双语目录宿主测试（27 项通过）、主屏紧凑化（状态卡 96dp、2×2 动作网格）；中英截图见 [ui/](../artifacts/agent_os/next_stage/ui)。
- 2026-10-31：F4 完成——同步入口与自动同步开关上线（隔离安装验证），并修复配对码方向不一致。
- 2026-10-31：新增 [UI/UX 重构计划](ui_refactor_plan.md)（F4 完成后执行，紧凑布局 + 中英双语）。
- 2026-10-31：同步绑定改为从 PeerId 推导公钥；宿主 + 真机用例通过，简化后续配对记录。
- 2026-10-31：B3 完成——工作流分享到测试接收器，内容 274 字节一致；结果未知与不重放已记录。
- 2026-10-31：F4 前置设计完成——[sync_ui_design.md](sync_ui_design.md)（种子持久化、配对公钥列、同步入口、开关条件与两安装测试计划）。
- 2026-10-31：A2、D1 完成——拔线点测：基线 240 mAh/h、模型负载 588 mAh/h，温度 +2.6 °C；单次、无控温。
- 2026-10-31：B4、B5 完成——正式应用读真实摘要（均为结构化字段）并走完启用/授权/撤销/拒绝。
- 2026-10-31：写出[剩余里程碑执行手册](remaining_work_runbook.md)，并清理正式应用里遗留的合成任务。
- 2026-10-31：D4 完成——正式应用内生成、审核、系统保存与读回核验；模型输出重复且超长。
- 2026-10-31：E3 草稿完成——威胁模型与审计范围就绪，等待外部审计方。
- 2026-10-31：E1 完成——用户选定方案 A（现有证书侧载 + 标注），托管确认已记录。
- 2026-10-31：E1 草稿完成（待签署）——[production_signing_decision.md](production_signing_decision.md)；F4 标注为依赖同步入口。
- 2026-10-31：D3 完成——长上下文有明确上限，多轮正常，并发串行拒绝，取消 335 ms 返回。
- 2026-10-31：D2 完成——1.5B 模型 50 题 26/50；JSON 全被代码围栏包住，去围栏后 10/10 可解析。
- 2026-10-31：F1 完成——v4 白名单条件 max_bytes，旧模板兼容，端到端阻断分享草稿；无创建界面。
- 2026-10-31：F2 完成——规则规划器 11/11 基线 + 决策记录；模型对照待 D2。
- 2026-10-31：C4 完成——每请求授权复核 + 撤销后拒绝并结束会话；空闲会话不主动断开、回执缺失已记录。
- 2026-10-31：C6 完成——schema 9 候选内容持久化，38 用例脚本通过（恢复/重试/收敛/冲突/选择/删除）。
- 2026-10-31：C6 冲突——发现候选内容未持久化导致冲突无法传播；需 schema 9。
- 2026-10-31：C6 端到端——两套安装完成交换与删除传播；冲突选择/重试/回执未做。
- 2026-10-31：C6 记录层——导出/合并/墓碑/回滚恢复 4 项真机通过；尚未经传输搬运。
- 2026-10-31：C6 进展——多 peer 允许列表 + JNI 会话回调打通；记录同步未做。
- 2026-10-31：C4 进展——撤销/轮换/重入在记录与界面层通过；实时断开与回执失效留待 C6。
- 2026-10-31：C3 完成——配对表/确认码/设置页对话框/拒绝路径通过，记录跨重启保持；对端指纹为合成。
- 2026-10-31：C3 进展——Android arm64 构建 + JNI 探针通过（回环传输、Keystore 验签、篡改拒绝）；配对流程未做。
- 2026-10-30：C5 完成——schema 7 + memory_versions + 事务内合并/解决；隔离真机 5 用例通过。
- 2026-10-30：C5 进展——纯合并规则 + 7 项宿主断言完成；AgentStore 持久化与设备验收待做。
- 2026-10-30：C2 完成——sync crate 建立，10 项单测 + 两进程回环互通 + 未配对拒绝；未接 Android。
- 2026-10-30：E2 完成——两套恢复密钥各签一份测试 APK 并验签，证书与备份记录及已安装应用一致；临时材料已删。
- 2026-10-30：C1 完成——设计草稿经操作人批准，作为 C2–C6 依据。
- 2026-10-30：E4 完成——发布检查单 + 回滚演练（校验器拒绝同版本、系统拒绝降级、更高 versionCode 升级成功）。
- 2026-10-30：E2 受阻——签名备份归档可解密，但钥匙串条目 `org.traceform.edge.archive` 连续两次返回 exit 161，需要操作人放行后才能签测试 APK。
- 2026-10-30：C1 草稿完成（待评审）——[sync_protocol_design.md](sync_protocol_design.md)。
- 2026-10-30：A4 完成（仅整机重启）——未知结果任务、无自动重放、档案可读、授权不继承四项通过；断电与损坏未测。
- 2026-10-30：A7 完成——0.6.14 在正式应用首次启动申请通知权限，拒绝→设置页重试→允许全流程通过；隔离包复现拒绝提示且不崩溃。
- 2026-10-30：A6、B1 完成——导出取消/错误口令、过期删除审核的拒绝与重新审核路径均通过。
- 2026-10-30：A3、B2 完成；A6 部分完成（成功路径），取消/错误口令待补；新增 A7（正式应用通知权限申请）。
- 2026-10-30：A5 完成——[system_ui_matrix.md](system_ui_matrix.md) 建立，13 个系统入口逐项标注；新增 A6（档案导出保存 UI 验收）。
- 2026-10-30：A1 完成——0.5.3 隔离源包向当前代码隔离目标包迁移合成档案通过，收据已入库；未覆盖正式数据、断电、第二台设备。
