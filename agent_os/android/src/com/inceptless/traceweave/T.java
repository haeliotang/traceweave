// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.util.LinkedHashMap;
import java.util.Map;

/** Bilingual string catalog: every key carries both languages, so a missing side fails at startup. */
public final class T {
    private static final Map<String, String[]> STRINGS = new LinkedHashMap<>();

    private static void add(String key, String en, String zh) {
        if (en == null || en.isEmpty() || zh == null || zh.isEmpty())
            throw new IllegalStateException("Missing translation for " + key);
        STRINGS.put(key, new String[]{en, zh});
    }

    static {
        add("nav.memory", "Memory Vault", "加密记忆库");
        add("nav.settings", "Settings", "扩展与设置");
        add("nav.console", "Console", "控制台与工具");
        add("task.section", "AI tasks", "智能体任务");
        add("task.new", "New agent task", "新建智能体任务");
        add("task.hint", "Goal, e.g. plan a camping checklist", "任务目标，如：制定露营清单");
        add("task.submit", "Submit & plan", "提交并规划");
        add("task.calendar", "Calendar task", "新建日程任务");
        add("task.file", "Verified file task", "新建文件任务");
        add("task.workflow", "Workflows", "可复用工作流");
        add("task.center", "Task center", "任务中心");
        add("status.hardware", "Hardware", "硬件");
        add("status.planner", "Local planner", "本地规划");
        add("status.daemon", "Daemon", "守护进程");
        add("status.archive", "Archive", "加密归档");
        add("status.sensors", "Sensors", "环境感知");
        add("status.vision", "Vision/PTT", "视觉/PTT");
        add("status.model_missing", "Model runtime unavailable", "模型运行库不可用");
        add("status.model_present", "Model file present", "模型文件已导入");
        add("status.daemon_off", "Off in this build · tap for details", "此版本未启用 · 点击查看说明");
        add("status.archive_local", "AES-GCM · local only", "AES-GCM · 仅本机");
        add("status.sensors_off", "Off · tap to enable", "已关闭 · 点击开启");
        add("status.vision_off", "OCR off · ring off", "OCR 关闭 · 指环未连");
        add("settings.section_data", "Data & archive", "数据与存档");
        add("settings.section_sync", "Sync", "同步");
        add("settings.section_services", "Services & extensions", "服务与扩展");
        add("settingspanel.1", "Data Management & Providers", "数据管理与扩展服务");
        add("settingspanel.2", "Export Archive", "加密导出");
        add("settingspanel.3", "Import Archive", "导入档案");
        add("settingspanel.4", "Enable notifications", "启用通知");
        add("settingspanel.5", "Pair device", "配对设备");
        add("settingspanel.6", "Manage", "管理设备");
        add("settingspanel.7", "Configure Traceweave Provider", "配置 Traceweave Provider");
        add("settingspanel.8", "Configure Hybrid Cloud Inference", "配置端云协同推理");
        add("settingspanel.9", "Close", "关闭");
        add("settingspanel.10", "Disable Traceweave Provider?", "停用 Traceweave Provider？");
        add("settingspanel.11", "Disabling revokes Traceweave task grants in this process. You remain in control of saved Traceweave-sourced memories.", "停用后会撤销当前进程中的 Traceweave 任务授权。已保存的 Traceweave 来源记忆仍由你管理。");
        add("settingspanel.12", "Keep enabled", "继续启用");
        add("settingspanel.13", "Disable", "停用");
        add("settingspanel.14", "Trusted Traceweave summary service is unavailable or unauthorized; check the Edge version and signer.", "Traceweave 可信摘要服务未就绪或未获授权；请检查 Edge 版本及签名");
        add("settingspanel.15", "Enable optional Traceweave Provider?", "启用可选 Traceweave Provider？");
        add("settingspanel.16", "Enabling adds Traceweave to task capabilities. Each read still requires separate authorization for that task. Edge reads its own history; Agent OS does not open the file, start sensor collection, or access the network. Saving a result as memory requires another confirmation.", "启用后，Traceweave 才会出现在任务的能力列表中。每次读取仍需为具体任务单独授权；Edge 服务会只读查询自己的历史库，Agent OS 不直接打开该文件，不启动传感器采集或访问网络。保存结果为记忆还需再次确认。");
        add("settingspanel.17", "Cancel", "取消");
        add("settingspanel.18", "Enable", "启用");
        add("settingspanel.19", "Disable Traceweave Provider", "停用 Traceweave Provider");
        add("settingspanel.20", "Enable Traceweave Provider", "启用 Traceweave Provider");
        add("settingspanel.21", "Enabled; each read requires per-task auth, zero passive sensor capture.", "已启用；读取仍需逐任务授权，且不会启动传感器采集。");
        add("settingspanel.22", "Enabled in settings, but the trusted summary service is unavailable.", "设置已启用，但可信摘要服务不可用。");
        add("settingspanel.23", "Disabled by default. Reads/saves always require explicit user confirmation.", "默认关闭。启用本身不会读取数据；每次读取和保存为记忆都需单独确认。");
        add("settingspanel.24", "Configure Cloud Planning", "设置云端规划参数");
        add("settingspanel.25", "Configure Optional Cloud Planning", "配置可选云端规划");
        add("settingspanel.26", "Allow cloud planning previews (approval required for each request)", "允许云端规划预览（每次请求仍需单独授权）");
        add("settingspanel.27", "Endpoint URL, e.g. https://api.openai.com/v1/chat/completions", "端点 URL，例如 https://api.openai.com/v1/chat/completions");
        add("settingspanel.28", "API Key (optional)", "API Key（可选）");
        add("settingspanel.29", "Show API Key", "显示 API Key");
        add("settingspanel.30", "Hide API Key", "隐藏 API Key");
        add("settingspanel.31", "Show API Key", "显示 API Key");
        add("settingspanel.32", "Model name, e.g. gpt-4o-mini or qwen2.5:7b", "模型名称，例如 gpt-4o-mini 或 qwen2.5:7b");
        add("settingspanel.33", "Configure Hybrid Cloud Inference", "配置端云协同推理");
        add("settingspanel.34", "Cancel", "取消");
        add("settingspanel.35", "Save Config", "保存配置");
        add("settingspanel.36", "Hybrid cloud inference configuration updated", "端云协同配置已更新");
        add("memorydetailpanel.1", "User-confirmed suggestion", "用户已确认的建议");
        add("memorydetailpanel.2", "Legacy inference · unreviewed", "历史自动推断 · 未确认");
        add("memorydetailpanel.3", "User provided", "你提供");
        add("memorydetailpanel.4", " · User edited", " · 用户已修正");
        add("memorydetailpanel.5", " · Expired ", " · 已到期 ");
        add("memorydetailpanel.6", " · Expires ", " · 到期 ");
        add("memorydetailpanel.7", "Edit / expiration", "修改 / 有效期");
        add("memorydetailpanel.8", "Review legacy inference", "审核历史推断");
        add("memorydetailpanel.9", "Confirm this inference?", "确认这条推断？");
        add("memorydetailpanel.10", "Source: ", "来源：");
        add("memorydetailpanel.11", "Keep untrusted", "保留为未确认");
        add("memorydetailpanel.12", "Confirm for future tasks", "确认供后续任务使用");
        add("memorydetailpanel.13", "Tasks using this memory", "引用此记忆的任务");
        add("memorydetailpanel.14", "Historical task references", "历史任务引用");
        add("memorydetailpanel.15", "No task snapshots reference this memory.", "没有任务快照引用此记忆。");
        add("memorydetailpanel.16", "Close", "关闭");
        add("memorydetailpanel.17", "Memory detail", "记忆详情");
        add("memorydetailpanel.18", "Delete", "删除");
        add("memorydetailpanel.19", "Close", "关闭");
        add("memorydetailpanel.20", "Delete this memory?", "删除这条记忆？");
        add("memorydetailpanel.21", "Keep", "保留");
        add("memorydetailpanel.22", "Delete", "删除");
        add("memorydetailpanel.23", "Edit memory", "修改记忆");
        add("memorydetailpanel.24", "Cancel", "取消");
        add("memorydetailpanel.25", "Save", "保存");
        add("memorydetailpanel.26", "Choose a source", "选择来源");
        add("memorydetailpanel.27", "Delete ", "删除 ");
        add("memorydetailpanel.28", " selected records from ", " 条来源为 ");
        add("memorydetailpanel.29", "Review deletion", "确认删除范围");
        add("memorydetailpanel.30", "Cancel", "取消");
        add("memorydetailpanel.31", "Delete selected records", "删除选中记录");
        add("memorydetailpanel.32", "Cancel", "取消");
        add("ui.app_title", "Traceweave Agent OS", "Traceweave Agent OS");
        add("ui.en", "EN / 中", "中 / EN");
        add("ui.hardware", "Hardware", "硬件常驻");
        add("ui.tensor_g1_pixel_6a_nsynthetic_profile", "Tensor G1 · Pixel 6a\nSynthetic profile", "Tensor G1 · Pixel 6a\n模拟数据");
        add("ui.scheduler_simulation_n", "Scheduler simulation\n", "调度器模拟结果\n");
        add("ui.synthetic_tce_simulation", "Synthetic TCE simulation: ", "TCE 合成调度模拟: ");
        add("ui.local_planner", "Local Planner", "本地规划");
        add("ui.daemon", "Daemon", "守护进程");
        add("ui.encrypted_archive", "Encrypted Archive", "加密归档");
        add("ui.encrypted_memory_vault_n", "Encrypted memory vault\n", "加密记忆库\n");
        add("ui.sensors", "Sensors", "环境感知");
        add("ui.review", "Review", "审核");
        add("ui.enable_sensors_to_view_live_context", "Enable sensors to view live context", "请先启用感知，再查看实时状态");
        add("ui.vision_ptt", "Vision/PTT", "视觉/PTT");
        add("ui.accessibility_ocr_n", "Accessibility OCR\n", "无障碍破障定位\n");
        add("ui.physical_wakeup_ready", "Physical Wakeup Ready", "物理按键微秒唤醒");
        add("ui.new_agent_task", "New Agent Task", "新建智能体任务");
        add("ui.target", "Target: (", "焦点: (");
        add("ui.a11y_node_matched_n", "A11y Node: Matched\n", "无障碍破障: 匹配成功\n");
        add("ui.vision_target_located", "Vision Target: Located (", "视觉破障定位成功: 焦点坐标 (");
        add("ui.target_not_found_na11y_node_standby_n", "Target: Not Found\nA11y Node: Standby\n", "目标: 扫描未命中\n无障碍树: 监听待命\n");
        add("ui.vision_mismatch", "Vision mismatch: ", "视觉扫描未命中: ");
        add("ui.encrypted_memory_vault", "Encrypted Memory Vault", "用户记忆与知识库");
        add("ui.search_memories", "Search memories...", "搜索记忆内容...");
        add("ui.record_a_user_preference_fact_or_workflo", "Record a user preference, fact, or workflow...", "记录一条个人偏好、重要事实或固定工作流（来源标记为你提供）");
        add("ui.save_encrypted_memory", "Save Encrypted Memory", "保存加密记忆");
        add("ui.review_deletion_by_source", "Review deletion by source", "按来源审核删除");
        add("ui.close", "Close", "关闭");
        add("ui.no_paired_devices", "No paired devices", "没有已配对设备");
        add("ui.paired_devices", "Paired devices", "已配对设备");
        add("ui.revoke_pairing", "Revoke pairing", "撤销配对");
        add("ui.cancel", "Cancel", "取消");
        add("ui.revoke", "Revoke", "撤销");
        add("ui.pairing_revoked", "Pairing revoked", "配对已撤销");
        add("ui.console_diagnostics_hub", "Console & Diagnostics Hub", "交互中枢与诊断控制台");
        add("ui.live_audio_standby_16khz_neon_simd", "Live Audio: Standby · 16kHz NEON SIMD", "实时拾音: 待命中 · 16kHz NEON SIMD");
        add("ui.launch_capsule", "Launch Capsule", "开启悬浮胶囊");
        add("ui.grant_floating_capsule_permission", "Grant Floating Capsule Permission", "开启悬浮胶囊权限");
        add("ui.settings", "Settings", "前往设置");
        add("ui.floating_capsule_active", "Floating capsule active", "悬浮胶囊已开启");
        add("ui.hide_capsule", "Hide Capsule", "隐藏胶囊");
        add("ui.floating_capsule_hidden", "Floating capsule hidden", "悬浮胶囊已隐藏");
        add("ui.live_audio", "Live Audio", "实时拾音");
        add("ui.synth_test", "Synth Test", "合成压测");
        add("ui.enable_sensors", "Enable sensors", "启用感知");
        add("ui.sensor_monitoring_stopped", "Sensor monitoring stopped", "已停止传感器采集");
        add("ui.vision_ocr", "Vision OCR", "真机视觉");
        add("ui.console", "Console", "控制台");
        add("ui.vision", "Vision", "视觉");
        add("ui.vision_target", "Vision Target: (", "视觉定位成功: (");
        add("ui.silent_shot", ") · Silent Shot: ", ") · 静默截屏: ");
        add("ui.vision_target_2", "Vision Target: (", "真机视觉定位: (");
        add("ui.capture_code", ") [Capture Code: ", ") [截屏码: ");
        add("ui.vision_mismatch_2", "Vision mismatch: ", "视觉匹配未命中: ");
        add("ui.locate_error", "Locate error: ", "定位异常: ");
        add("ui.ptt_key", "PTT Key", "PTT 按键");
        add("ui.release_ptt", "Release PTT", "松开 PTT");
        add("ui.latency", "latency", "延迟");
        add("ui.tce_graph", "TCE Graph", "TCE 异构算力");
        add("ui.tce_nominal", "TCE Nominal: ", "TCE 常规调度: ");
        add("ui.thermal_shed", "Thermal Shed", "热降频协同");
        add("ui.thermal_throttling", "Thermal Throttling: ", "热敏避险降频: ");
        add("ui.draft_only_no_plan_yet", "Draft only · no plan yet", "仅草稿 · 尚未生成计划");
        add("ui.next", " · next: ", " · 下一步：");
        add("ui.review_file_and_receipt", "Review file and receipt", "查看文件与回执");
        add("ui.review_selected_task_memories", "Review selected task memories", "查看本任务选定的记忆");
        add("ui.task_stays_local_n_n", "Task stays local.\n\n", "此任务保持本地。\n\n");
        add("ui.selected_memory_snapshots", "Selected memory snapshots", "选定的记忆快照");
        add("ui.completed", "Completed", "已完成");
        add("ui.outcome_unknown", "Outcome unknown", "结果未知");
        add("ui.cancelled", "Cancelled", "已取消");
        add("ui.details", "Details", "详情");
        add("ui.review_workflow", "Review workflow", "审阅工作流");
        add("ui.start", "Start", "开始");
        add("ui.retry", "Retry", "重试");
        add("ui.resume", "Resume", "继续");
        add("ui.pause", "Pause", "暂停");
        add("ui.delete", "Delete", "删除");
        add("ui.edit_and_review_suggestions_individually", "Edit and review suggestions individually", "逐条修改与审核候选");
        add("ui.source_task", "Source task: ", "来源任务：");
        add("ui.confirm_long_term_memory", "Confirm long-term memory", "确认长期记忆");
        add("ui.later", "Later", "稍后");
        add("ui.reject_all", "Reject all", "全部拒绝");
        add("ui.confirm_and_save_all", "Confirm and save all", "确认并保存全部");
        add("ui.draft_ready_confirm", "[Draft ready · confirm]", "[草稿就绪 · 待确认]");
        add("ui.handed_off_outcome_unknown", "[Handed off · outcome unknown]", "[已交接 · 结果未知]");
        add("ui.failed", "[Failed]", "[失败]");
        add("ui.cancelled_2", "[Cancelled]", "[已取消]");
        add("ui.historical_entry_no_receipt", "[Historical entry · no receipt]", "[历史记录 · 无成功回执]");
        add("ui.done", "[Done]", "[已完成]");
        add("ui.awaiting_grant", "[Awaiting Grant]", "[等待授权]");
        add("ui.running", "[Running]", "[执行中]");
        add("ui.pending", "[Pending]", "[待执行]");
        add("ui.step", " Step ", " 步骤 ");
        add("ui.text", ": ", "：");
        add("ui.review_action_draft", "Review action draft", "预览并确认动作");
        add("ui.local_summary_prepared", "Local summary prepared", "本地摘要已生成");
        add("ui.on_device_verification_no_external_permi", "On-device verification (no external permissions required)", "端侧多步核对（无需外部权限）");
        add("ui.observation", "Observation: ", "观察结果：");
        add("ui.revoke_step_grant", "Revoke step grant", "撤销此步骤授权");
        add("ui.demo_note", "Demo Note", "示例便笺");
        add("ui.synthesis_status", "Synthesis Status", "合成状态");
        add("ui.select_cross_app_source", "Select Cross-App Source", "选择跨应用状态来源");
        add("ui.cross_app_status", "Cross-App Status", "跨应用状态");
        add("ui.traceweave_local_history_summary", "Traceweave Local History Summary", "Traceweave 本机历史摘要");
        add("ui.traceweave_provider_unavailable_trusted_s", "Traceweave Provider unavailable: trusted summary service not granted", "Traceweave Provider 不可用：可信摘要服务未就绪或未获授权");
        add("ui.allow_this_task_to_query_retained_local", "Allow this task to query retained local history through the scoped Traceweave Binder service and run a bounded local simulation in Edge. Agent OS does not open the history database, start sensor collection, or access the network. The result appears in this task. Access is limited to this task and capability for at most 5 minutes, clears when the process restarts, and can be revoked at any time.", "允许此任务通过 Traceweave 的受控 Binder 接口，在 Edge 进程内只读查询本机保留历史并运行固定范围的本机模拟。Agent OS 不会直接访问历史库，也不会启动传感器采集或访问网络。结果会显示在本任务界面。授权仅限此任务和此能力范围，最多 5 分钟有效；进程重启后清除，也可随时撤销。");
        add("ui.deny", "Deny", "拒绝");
        add("ui.allow_for_5_minutes", "Allow for 5 minutes", "授权 5 分钟");
        add("ui.traceweave_local_history_summary_2", "Traceweave local history summary", "Traceweave 本机历史摘要");
        add("ui.done_2", "Done", "完成");
        add("ui.save_as_factual_memory", "Save as factual memory", "保存为事实记忆");
        add("ui.summary_saved_as_a_traceweave_sourced_fac", "Summary saved as a Traceweave-sourced factual memory", "摘要已作为 Traceweave 来源的事实记忆保存");
        add("ui.archive_passphrase", "Archive passphrase", "档案口令");
        add("ui.unlock_archive", "Unlock archive", "解锁档案");
        add("ui.import_cancelled", "Import cancelled", "导入已取消");
        add("ui.enter_the_archive_passphrase", "Enter the archive passphrase", "请输入档案口令");
        add("ui.confirm_archive_import", "Confirm archive import", "确认导入档案");
        add("ui.import", "Import", "导入");
        add("ui.memory_conflict", "Memory conflict ", "记忆冲突 ");
        add("ui.on_this_device_n", "On this device:\n", "本机：\n");
        add("ui.n_nin_the_archive_n", "\n\nIn the archive:\n", "\n\n档案：\n");
        add("ui.use_archive", "Use archive", "采用档案");
        add("ui.keep_local", "Keep local", "保留本机");
        add("ui.none", "None", "无");
        add("ui.ntype", "\nType: ", "\n类型：");
        add("ui.source", " · Source: ", " · 来源：");
        add("ui.nexpires", "\nExpires: ", "\n有效期至：");
        add("ui.user_edited", " · User edited: ", " · 用户修改：");
        add("ui.yes", "Yes", "是");
        add("ui.no", "No", "否");
        add("ui.archive_imported", "Archive imported", "档案已导入");
        add("ui.import_failed", "Import failed", "导入失败");
        add("ui.enable_sensors_and_wait_for_a_motion_sta", "Enable sensors and wait for a motion-state change", "请启用感知并等待运动状态发生变化");
        add("ui.low_motion", "low motion", "低运动");
        add("ui.motion_detected", "motion detected", "检测到运动");
        add("ui.sensor_estimate_changed_from", "Sensor estimate changed from ", "传感器规则估计由 ");
        add("ui.to", " to ", " 变为 ");
        add("ui.review_before_saving_memory", "Review before saving memory", "保存记忆前审核");
        add("ui.discard", "Discard", "放弃");
        add("ui.confirm_and_save", "Confirm and save", "确认并保存");
        add("ui.observation_changed_review_it_again", "Observation changed; review it again", "观察已变化或采集已停止，请重新审核");
        add("ui.overlay_permission_granted_can_display_o", "Overlay Permission: Granted (Can display over any app)", "悬浮窗权限状态：已授权 (可在任意应用顶层呼出)");
        add("ui.overlay_permission_not_granted_click_bel", "Overlay Permission: Not Granted (Click below to grant in Settings)", "悬浮窗权限状态：未授权 (点击下方按钮前往系统设置开启)");
        add("ui.failed_2", "Failed", "失败");
        add("ui.scheduled_active", "Scheduled / active", "已调度 / 执行中");
        add("ui.awaiting_user", "Awaiting user", "等待用户");
        add("ui.paused", "Paused", "已暂停");
        add("ui.pending_2", "Pending", "待处理");
        add("ui.preference", "Preference", "偏好");
        add("ui.fact", "Fact", "事实");
        add("ui.workflow", "Workflow", "工作流");
        add("ui.floating_capsule_requires_permission_t", "Floating capsule requires permission to display over apps. Please tap Settings and enable 'Display over other apps'.", "悬浮胶囊需要在第三方应用与系统桌面顶层常驻显示。请点击“前往设置”，在系统列表中找到 Traceweave 并开启【在其他应用上层显示】。");
        add("ui.cloud_planning_requires_a_fresh_single", "Cloud planning requires a fresh, single-request approval. Later observations stay local.\n\n", "云端规划需要新的单次请求授权；后续步骤观察保持本地。\n\n");
        add("ui.these_are_suggestions_not_established", "These are suggestions, not established facts. Save only what you accept.\n\n", "以下为候选建议，不会自动成为事实。请只保存你认可的内容。\n\n");
        add("ui.a_file_is_complete_only_after_readback", "A file is complete only after readback matches the approved text. Recovery verifies without writing again.", "仅在文件读回内容与确认文本一致后完成；恢复只核验，不重新写入。");
        add("ui.saving_sending_is_handled_by_the_recei", "Saving/sending is handled by the receiving app. A return code is not a verified receipt; dispatched actions are never replayed automatically.", "保存或发送由目标应用处理，返回码不是成功回执；已交接动作不会自动重放。");
        add("ui.n_nthis_simulated_summary_uses_locally", "\n\nThis simulated summary uses locally retained Traceweave history. It is not a verified prediction or causal conclusion.", "\n\n此结果来自 Traceweave 本机保留历史的模拟摘要，不是经验证的预测或因果结论。");
        add("ui.review_conflicting_memories_before_imp", "Review conflicting memories before importing. Deletions take priority; existing tasks stay local.", "导入前逐条审核冲突记忆。删除标记优先；已有任务保留本机版本。");
        add("ui.source_accelerometer_gyroscope_3_secon", "Source: accelerometer + gyroscope; 3-second rule window. This is an observation, not a personal habit.\nObserved: ", "来源：加速度计与陀螺仪，3 秒规则窗口。这是一次观察，不代表个人习惯。\n观察时间：");
        add("taskreview.review_task_context", "Review task context", "审核本次任务上下文");
        add("taskreview.task_goal", "Task goal", "任务目标");
        add("taskreview.select_memories_for_this_task_nothing", "Select memories for this task. Nothing is selected automatically. Stored snapshots remain with its history.", "选择本次任务允许使用的记忆，默认不选；选定快照随任务历史保留。");
        add("taskreview.maximum_output_tokens_for_this_request", "Maximum output tokens for this request (input tokens and actual cost are not capped here):", "本次请求的最大输出 token 数（输入 token 和实际费用不受此项限制）：");
        add("taskreview.plan_locally_keep_this_task_local", "Plan locally · keep this task local", "本地规划 · 此任务保持本地");
        add("taskreview.preview_one_cloud_planning_request", "Preview one cloud planning request", "预览本次云端规划请求");
        add("taskreview.back", "Back", "返回");
        add("taskreview.enter_a_task_goal_up_to_2000_character", "Enter a task goal (up to 2000 characters)", "请输入 1–2000 字的任务目标");
        add("taskreview.task_already_started", "Task already started", "任务已开始，不能替换上下文");
        add("taskreview.generating_on_device", "Generating on device…", "正在设备上生成文稿…");
        add("taskreview.the_goal_and_selected_memories_stay_on", "The goal and selected memories stay on this device. The result requires review before saving.", "目标和所选记忆保留在设备上。生成结果需要审核后才能保存。");
        add("taskreview.cancel_generation", "Cancel generation", "取消生成");
        add("taskreview.on_device_draft_unavailable", "On-device draft unavailable", "端侧文稿未生成");
        add("taskreview.check_the_model_and_selected_context_t", "Check the model and selected context, then try again or use the local template.", "请检查模型和所选上下文，然后重试或使用本地模板。");
        add("taskreview.review_context_and_retry", "Review context and retry", "返回检查上下文并重试");
        add("taskreview.use_local_template", "Use local template", "使用本地模板");
        add("taskreview.draft_with_on_device_model", "Draft with on-device model", "使用端侧模型生成文稿");
        add("taskreview.set_up_on_device_model", "Set up on-device model", "配置端侧模型");
        add("taskreview.exact_request_preview", "Exact request preview", "本次实际请求预览");
        add("taskreview.endpoint", "Endpoint: ", "目标端点：");
        add("taskreview.model", "Model: ", "模型：");
        add("taskreview.request_bytes", "Request bytes: ", "请求字节数：");
        add("taskreview.the_provider_must_support_max_tokens_t", "The provider must support max_tokens. This limits output tokens, not input usage or monetary cost.", "服务商需支持 max_tokens。此项限制输出 token，不限制输入用量或实际费用。");
        add("taskreview.the_request_below_includes_the_goal_se", "The request below includes the goal, selected memories and capability descriptions. Pattern redaction cannot guarantee removal of all sensitive information. Approval is for this planning request only; later observations stay local.", "下方为将发送的目标、所选记忆及能力描述。规则脱敏不能保证移除所有敏感信息。授权仅限本次规划，后续步骤观察保持本地。");
        add("taskreview.the_model_proposes_text_only_review_an", "The model proposes text only. Review and edit its draft before separately confirming a file save.", "模型仅提出文稿。返回后先审核、编辑全文，再单独确认文件保存；发送请求不会授权写文件。");
        add("taskreview.allow_this_planning_request_once", "Allow this planning request once", "仅允许本次规划发送");
        add("taskreview.cloud_settings_changed_review_a_new_re", "Cloud settings changed; review a new request", "云端设置已改变，请重新预览请求");
        add("taskreview.sending_the_approved_request", "Sending the approved request…", "正在发送已授权的本次请求…");
        add("taskreview.cancellation_discards_the_result_a_req", "Cancellation discards the result; a request already sent cannot be recalled.", "取消将丢弃返回结果；已发出的请求无法收回。");
        add("taskreview.cancel_task_and_discard_response", "Cancel task and discard response", "取消任务并丢弃返回结果");
        add("taskreview.request_did_not_produce_a_usable_plan", "Request did not produce a usable plan", "本次请求未获得可用计划");
        add("taskreview.no_automatic_retry_will_be_sent_you_ca", "No automatic retry will be sent. You can plan locally or review a new request.", "不会自动重发。可以改为本地规划，或返回重新预览新请求。");
        add("taskreview.plan_locally", "Plan locally", "改为本地规划");
        add("taskreview.review_a_new_request", "Review a new request", "重新审核新请求");
        add("taskreview.keep_local_do_not_send", "Keep local · do not send", "保持本地 · 不发送");
        add("taskreview.revoke_preview_and_edit_context", "Revoke preview and edit context", "撤销预览并修改上下文");
        add("documenttask.verified_markdown_task", "Verified Markdown task", "可验证的 Markdown 任务");
        add("documenttask.task_goal", "Task goal", "任务目标");
        add("documenttask.select_the_memories_to_use_nothing_is", "Select the memories to use. Nothing is selected automatically. This editor works locally.", "选择本次使用的记忆，默认均不选。此编辑器在本地生成草稿。");
        add("documenttask.review_context_and_preview_model_docum", "Review context and preview model document request", "审核上下文并预览模型文稿请求");
        add("documenttask.generate_local_markdown_draft", "Generate local Markdown draft", "生成本地 Markdown 草稿");
        add("documenttask.task_no_longer_exists", "Task no longer exists", "任务已不存在");
        add("documenttask.save_as_workflow_template", "Save as workflow template", "保存为工作流模板");
        add("documenttask.model_proposal_review_before_saving", "Model proposal · review before saving", "模型建议文稿 · 请审核后再保存");
        add("documenttask.on_device_model_proposal_review_before", "On-device model proposal · review before saving", "端侧模型建议文稿 · 请审核后再保存");
        add("documenttask.review_the_full_text_then_choose_a_loc", "Review the full text, then choose a local file. The selected document will be written once and read back. Cloud-drive providers handle their own uploads.", "请核对全文后选择本机保存位置。只写入选中的文件一次，再读回核验；云盘提供者自行处理上传。");
        add("documenttask.confirm_text_and_choose_file", "Confirm text and choose file", "确认内容并选择保存文件");
        add("documenttask.cancel_before_saving", "Cancel before saving", "保存前取消");
        add("documenttask.content_verified_by_readback", "Content verified by readback", "内容已通过读回核验");
        add("documenttask.historical_readback_receipt", "Historical readback receipt", "历史读回核验回执");
        add("documenttask.task_state", "Task state: ", "任务状态：");
        add("documenttask.last_verified", "Last verified: ", "最近核验时间：");
        add("documenttask.historical_receipt_only_select_a_file", "Historical receipt only; select a file here to verify. File access is not transferred in an archive.", "仅保留历史回执；请在此设备重新选择文件核验，档案不携带文件访问权限。");
        add("documenttask.workflow_next_step_review_a_calendar_d", "Workflow next step: review a calendar draft", "工作流下一步：审核日历草稿");
        add("documenttask.workflow_next_step_review_a_share_draf", "Workflow next step: review a share draft", "工作流下一步：审核分享草稿");
        add("documenttask.continue_to_share_draft", "Continue to share draft", "继续：创建分享草稿");
        add("documenttask.continue_to_a_separate_calendar_draft", "Continue to a separate calendar draft. It requires its own confirmation; no event is created automatically.", "可以继续创建独立的日历草稿；需要再次确认，不会自动创建日程。");
        add("documenttask.continue_to_calendar_draft", "Continue to calendar draft", "继续：创建日历草稿");
        add("documenttask.verify_existing_file_read_only", "Verify existing file (read only)", "只读核验现有文件");
        add("documenttask.select_file_to_verify_read_only", "Select file to verify (read only)", "重新选择文件核验（只读）");
        add("documenttask.back_to_tasks", "Back to tasks", "返回任务");
        add("documenttask.checking_the_verified_file_before_shar", "Checking the verified file before sharing…", "正在检查已核验文件，准备分享草稿…");
        add("documenttask.checking_the_selected_file", "Checking the selected file…", "正在核验选中的文件…");
        add("workflow.reusable_document_workflows", "Reusable document workflows", "可复用文稿工作流");
        add("workflow.each_run_creates_a_new_task_choose_mem", "Each run creates a new task. Choose memories and approve cloud/file access again. Templates carry no grants.", "每次运行创建独立任务，重新选择记忆并批准云端或文件访问；模板不携带授权。");
        add("workflow.workflow_name", "Workflow name", "工作流名称");
        add("workflow.goal_template_containing_input", "Goal template containing {{input}}", "包含 {{input}} 的目标模板");
        add("workflow.after_verified_file_offer_a_separately", "After verified file, offer a separately approved calendar draft", "文件核验后，继续创建需单独确认的日历草稿");
        add("workflow.after_verified_file_offer_a_separately_2", "After verified file, offer a separately approved share draft", "文件核验后，继续创建需单独确认的分享草稿");
        add("workflow.save_workflow_template", "Save workflow template", "保存工作流模板");
        add("workflow.unsupported_workflow_inspect_or_delete", "Unsupported workflow · inspect or delete it in Memory Vault", "不支持的工作流 · 可在记忆库检查或删除");
        add("workflow.expired_renew_in_memory_vault", " · Expired; renew in Memory Vault", " · 已到期，请在记忆库更新有效期");
        add("workflow.nsteps_verified_file_calendar_draft", "\nSteps: verified file → calendar draft", "\n步骤：核验文件 → 日历草稿");
        add("workflow.nsteps_verified_file_share_draft", "\nSteps: verified file → share draft", "\n步骤：核验文件 → 分享草稿");
        add("workflow.input_for_this_run", "Input for this run", "本次运行的输入参数");
        add("workflow.review_a_new_run", "Review a new run", "审核新的一次运行");
        add("workflow.delete_template_keep_run_history", "Delete template · keep run history", "删除模板 · 保留运行历史");
        add("workflow.delete_this_template_previous_runs_and", "Delete this template? Previous runs and files remain.", "删除此模板？已有运行历史和文件仍保留。");
        add("workflow.cancel", "Cancel", "取消");
        add("workflow.delete", "Delete", "删除");
        add("workflow.back", "Back", "返回");
        add("localmodel.on_device_draft_model", "On-device draft model", "端侧文稿模型");
        add("localmodel.status", "Status", "状态");
        add("localmodel.import", "Import", "导入");
        add("localmodel.choose_model_file", "Choose model file", "选择模型文件");
        add("localmodel.no_file_picker_available", "No file picker available", "无法打开文件选择器");
        add("localmodel.cancel_import", "Cancel import", "取消导入");
        add("localmodel.cancelling_import", "Cancelling import…", "正在取消导入…");
        add("localmodel.actions", "Actions", "操作");
        add("localmodel.delete_local_model", "Delete local model", "删除本地模型");
        add("localmodel.delete_the_local_model_file", "Delete the local model file?", "删除本机模型文件？");
        add("localmodel.cancel", "Cancel", "取消");
        add("localmodel.delete", "Delete", "删除");
        add("localmodel.back", "Back", "返回");
        add("localmodel.importing_and_verifying_the_selected_f", "Importing and verifying the selected file…", "正在导入并核验所选文件…");
        add("localmodel.model_imported_and_verified", "Model imported and verified.", "模型已导入并核验。");
        add("localmodel.import_failed_or_cancelled_the_previou", "Import failed or cancelled; the previous model was retained.", "导入失败或已取消；原有模型未被替换。");
        add("localmodel.could_not_delete_the_model", "Could not delete the model.", "无法删除模型。");
        add("localmodel.model_file_present", "Model file present.", "本机已有模型文件。");
        add("localmodel.no_model_installed", "No model installed.", "尚未导入模型。");
        add("localmodel.local_runtime_is_unavailable_on_this_d", " Local runtime is unavailable on this device or build.", " 此设备或构建上的端侧运行库不可用。");
        add("sync.sync", "Sync: ", "同步：");
        add("sync.runtime_unavailable_in_this_build", "runtime unavailable in this build", "此构建不包含同步运行库");
        add("sync.enter_host_port", "Enter the address as 192.168.0.25:47961",
            "请按 192.168.0.25:47961 的形式输入地址");
        add("sync.pairing", "Pairing…", "正在配对…");
        add("sync.peer_synced", "Peer synced", "对端已完成同步");
        add("settings.cloud_planning_is_disabled_task_planni", "Cloud planning is disabled. Task planning and synthesis run locally.", "云端规划已关闭，任务规划与综合分析在本地运行。");
        add("settings.saving_this_configuration_sends_no_tas", "Saving this configuration sends no task. For each task, select memories, preview the exact endpoint and payload, then approve one planning request or keep the task local. Pattern redaction can miss sensitive information. Failed requests are not resent automatically; later execution observations stay local.", "保存配置不会发送任务。每次任务需选择记忆、预览实际端点与请求内容，再决定仅允许本次规划或保持本地。规则脱敏可能遗漏敏感信息；请求失败不自动重发，后续执行观察保持本地。");
        add("settings.use_https_for_cloud_endpoints_http_is", "Use HTTPS for cloud endpoints; HTTP is allowed only on this device.", "云端端点必须使用 HTTPS；仅允许本机回环地址使用 HTTP。");
        add("settings.could_not_protect_the_api_key_with_and", "Could not protect the API key with Android Keystore; configuration was not saved.",
            "无法使用 Android Keystore 加密 API Key，配置未保存。");
        add("memorydetail.a_tombstone_prevents_old_archives_from", "A tombstone prevents old archives from restoring this record. Historical task snapshots and generated files retain their copies; delete those separately. You can review task references first.", "删除标记会随加密档案迁移，旧档案不能恢复这条记忆。历史任务快照和已生成文件中的副本仍保留，需要分别删除。可先查看任务引用。");
        add("memorydetail.expiration_excludes_this_memory_from_n", "Expiration excludes this memory from new task selections; existing task snapshots remain.", "到期后不再用于新任务选择；已有任务快照仍保留。工作流模板内容请在工作流界面管理。");
        add("memorydetail.workflow_templates_in_this_source_are", ". Workflow templates in this source are included. Existing task snapshots and files remain. Changes since this preview are rejected.", " 的记录（包括此来源的工作流模板）。已有任务快照和文件仍保留。预览后发生变化的记录将拒绝删除。");
        add("taskcenter.cancel_this_task_a_dispatched_external", "Cancel this task? A dispatched external effect cannot be undone here.", "取消此任务？已发出的外部动作无法在此撤回。");
        add("taskcenter.keep", "Keep", "保留");
        add("count.memories_archive", "%d memories\nOn-demand archive", "%d 条记忆\n按需加密归档");
        add("archive.ready", "Encrypted archive ready: %d memories · export/import on demand", "加密归档就绪：%d 条记忆 · 按需导出与导入");
        add("cap.grant_remaining", "%s grant remaining ~%d min", "%s 授权剩余约 %d 分钟");
        add("cap.not_granted", "%s: Not granted", "%s：未授权");
        add("cap.grant", "Grant %s", "授权%s");
        add("cap.read", "Read %s", "读取%s");
        add("cap.revoke", "Revoke %s grant", "撤销%s授权");
        add("cap.allow_details", "Allow this task to read %s. Access is limited to this task and capability for at most 5 minutes, clears when the process restarts, and can be revoked. No user memories or Traceweave data are read.", "允许此任务读取固定的%s。授权仅限本任务和此能力范围，最多 5 分钟有效；进程重启后失效，也可随时撤销。不会读取用户记忆或 Traceweave 数据。");
        add("cap.allow_title", "Allow %s?", "授权%s？");
        add("cap.denied", "Denied %s", "已拒绝%s");
        add("cap.allowed", "Allowed this task to read %s", "已授权此任务读取%s");
        add("task.steps_progress", "%d/%d steps", "%d/%d 步");
        add("task.expand_steps", " (%d steps) · Click to expand ▼", "（共 %d 步） · 点击展开详细内容 ▼");
        add("task.collapse_steps", " (%d steps) · Click to collapse ▲", "（共 %d 步） · 点击收起详细内容 ▲");
        add("task.review_suggestions", "Review memory suggestions (%d)", "审核候选记忆（%d）");
        add("task.grant_step", "Grant for this step", "为此步骤授权");
        add("task.pregrant_step", "Pre-grant for this step", "预先授权此步骤");
        add("archive.import_confirm", "Import the archive with the reviewed choices? Deletion markers take priority and will remove %d local memories and %d local tasks.", "按已审核的选择导入档案？删除标记优先，将删除本机 %d 条记忆和 %d 个任务。");
        add("archive.imported", "Imported tasks: %d; memories: %d; deletions: %d; conflicts: %d; archive choices: %d; skipped: %d", "导入完成：任务 %d 条，记忆 %d 条，删除标记 %d 条；记忆冲突 %d 条，采用档案 %d 条；跳过 %d 条");
        add("kind.preference", "Preference", "偏好");
        add("kind.fact", "Fact", "事实");
        add("kind.workflow", "Workflow", "工作流");
        add("pair.revoke_message", "Revoke access for %s? It must pair again.", "撤销 %s 的访问？它必须重新配对。");
        add("memory.expire_7", "Expire in 7 days", "7 天后到期");
        add("memory.expire_30", "Expire in 30 days", "30 天后到期");
        add("memory.no_expiration", "No expiration", "不设到期时间");
        add("settings.notify_on", "Notifications: enabled", "通知权限：已启用");
        add("settings.notify_off", "Notifications: not enabled", "通知权限：未启用");
        add("settings.paired_count", "Paired devices: %d", "已配对设备：%d");
        add("settings.cloud_configured", "Configured (Model: %s) · Each planning request needs its own preview and approval; execution observations stay local.", "已配置（模型：%s）· 每次规划请求仍需单独预览与授权；执行观察保持本地。");
        add("sync.paired_devices", "%d paired device(s)", "%d 台已配对设备");
        add("sync.changes_applied", "Synced; %d change(s) applied", "同步完成；应用 %d 条变更");
        add("sync.searching", "Searching the local network…", "正在搜索局域网…");
        add("sync.none_found", "No device found on this network", "局域网内没有发现设备");
        add("sync.pick_device", "Pick a device", "选择设备");
        add("sync.pairing", "Pairing…", "正在配对…");
        add("sync.waiting_other", "Waiting for the other device…", "正在等待对方设备…");
        add("sync.waiting_peer", "Waiting for the peer…", "正在等待对端…");
        add("sync.peer_synced", "Peer synced", "对端已完成同步");
        add("sync.need_pair", "Pair a device first",
            "请先配对一台设备");
        add("sync.no_runtime", "Sync runtime is not in this build", "此构建不包含同步运行库");
        add("memory.expire_90", "Expire in 90 days", "90 天后到期");
        add("memory.keep_expiration", "Keep current expiration", "保持当前有效期");
        add("memory.source_user", "User-provided", "你提供");
        add("memory.source_traceweave", "Traceweave", "Traceweave");
        add("memory.source_suggestions", "All confirmed / inferred suggestions (including sensor)", "全部 Agent 建议（含感知）");
        add("memory.source_sensor", "Sensor observations only", "仅感知观察");
        add("model.verified_on", "%s verified on this device.", "本机已校验：%s。");
        add("agentfloatingservice.traceweave_capsule", " Traceweave Capsule", " Traceweave 胶囊");
        add("agentfloatingservice.collapse", "Collapse ▲", "收起 ▲");
        add("agentfloatingservice.cross_app_jit_gate_request", " Cross-App JIT Gate Request", " 跨应用 JIT 门禁请求");
        add("agentfloatingservice.grant_5_min", "Grant 5 Min", "授权 5 分钟");
        add("agentfloatingservice.deny", "Deny", "拒绝");
        add("agentfloatingservice.core_local_rule_planner_ready", " Core: Local rule planner ready", " 核心运行: 本地规则规划已就绪");
        add("agentfloatingservice.vision_ocr", "Vision OCR", "真机视觉");
        add("agentfloatingservice.ptt_key", "PTT Key", "PTT 按键");
        add("agentfloatingservice.traceweave_os", "Traceweave OS", "主系统");
        add("agentfloatingservice.listening_16_khz", " Listening (16 kHz)", " 拾音中 (16kHz NEON)");
        add("agentfloatingservice.capturing_speech", " Capturing speech...", " 语音捕获中...");
        add("agentfloatingservice.new_agent_task", "New Agent Task", "新建智能体任务");
        add("agentfloatingservice.vision_sense", "Vision Sense: ", "视觉感知检测: ");
        add("agentfloatingservice.target_located", "Target located", "已定位焦点目标");
        add("agentfloatingservice.scanning_screen", "Scanning screen", "全屏扫描中");
        add("cloudfailure.the_request_timed_out_the_provider_may", "The request timed out. The provider may still have processed it.", "请求超时；服务商可能已经处理了请求。");
        add("cloudfailure.the_endpoint_could_not_be_reached_chec", "The endpoint could not be reached. Check the connection and settings.", "无法连接服务端，请检查网络和配置。");
        add("cloudfailure.the_provider_rejected_authentication_o", "The provider rejected authentication or access.", "服务商拒绝了身份验证或访问。");
        add("cloudfailure.the_provider_reported_a_rate_or_quota", "The provider reported a rate or quota limit.", "服务商报告请求频率或额度受限。");
        add("cloudfailure.the_provider_reported_a_server_error", "The provider reported a server error.", "服务商报告服务器错误。");
        add("cloudfailure.the_provider_rejected_the_request_chec", "The provider rejected the request; check its model and supported parameters.", "服务商拒绝了请求，请检查模型和支持的参数。");
        add("cloudfailure.the_response_was_unavailable_invalid_o", "The response was unavailable, invalid, or no longer authorized.", "响应不可用、格式不符合要求或授权已失效。");
        add("externalactionactivity.task_no_longer_exists", "Task no longer exists", "任务已不存在");
        add("externalactionactivity.review_external_action", "Review external action", "预览并确认外部动作");
        add("externalactionactivity.handed_to_another_app_saving_or_sendin", "Handed to another app. Saving or sending could not be verified. This action will not be replayed. Check the receiving app before creating another task.", "已交给外部应用，但无法验证是否保存或发送。此动作不会自动重放；再次创建任务前请先在目标应用检查。");
        add("externalactionactivity.action_state", "Action state: ", "动作状态：");
        add("externalactionactivity.back_to_tasks", "Back to tasks", "返回任务");
        add("externalactionactivity.title", "Title", "标题");
        add("externalactionactivity.text_to_share", "Text to share", "分享正文");
        add("externalactionactivity.create_draft_and_preview", "Create draft and preview", "生成日程草稿并预览");
        add("externalactionactivity.prepare_calendar_event", "Prepare calendar event", "准备日程");
        add("externalactionactivity.authorize_and_open_calendar", "Authorize and open calendar", "授权并打开日历");
        add("externalactionactivity.authorize_and_open_share_chooser", "Authorize and open share chooser", "授权并打开系统分享");
        add("externalactionactivity.cancel_before_handoff", "Cancel before handoff", "取消此动作");
        add("externalactionactivity.back", "Back", "返回");
        add("externalactionactivity.install_a_calendar_or_share_target_fir", "Install a calendar or share target first", "请先安装能处理此动作的日历或分享应用");
        add("externalactionactivity.share", "Share", "分享");
        add("externalactionactivity.start", "Start: ", "开始：");
        add("externalactionactivity.choose_date_and_time", "Choose date and time", "选择日期与时间");
        add("externalactionactivity.end", "End: ", "结束：");
        add("hardwareperipheralservice.ble_ring_disconnected", "BLE Ring: Disconnected", "BLE指环: 未连接");
        add("localmodelstatus.rule_based_planning_nmodel_runtime_una", "Rule-based planning\nModel runtime unavailable", "规则式规划\n模型运行库不可用");
        add("localmodelstatus.rule_based_planning_nno_model_file", "Rule-based planning\nNo model yet · tap to install", "规则式规划\n尚未安装模型 · 点击安装");
        add("localmodelstatus.model_file_present", "Model file present", "模型文件存在");
        add("memoryreviewactivity.task_no_longer_exists", "Task no longer exists", "任务已不存在");
        add("memoryreviewactivity.review_memory_suggestions", "Review memory suggestions", "逐条审核候选记忆");
        add("memoryreviewactivity.source_task", "Source task: ", "来源任务：");
        add("memoryreviewactivity.suggestions_are_not_facts_edit_and_acc", "Suggestions are not facts. Edit and accept or reject each item. Leaving a suggestion pending saves no memory.", "候选建议尚不是事实。可逐条修改后确认或拒绝；未处理项不会写入记忆。");
        add("memoryreviewactivity.suggestion", "Suggestion ", "候选 ");
        add("memoryreviewactivity.accepted", "Accepted: ", "已确认：");
        add("memoryreviewactivity.rejected", "Rejected", "已拒绝");
        add("memoryreviewactivity.previously_reviewed", "Previously reviewed: ", "历史审核结果：");
        add("memoryreviewactivity.confirm_this_edited_memory", "Confirm this edited memory", "确认本条修改后的记忆");
        add("memoryreviewactivity.reject_this_suggestion", "Reject this suggestion", "拒绝本条候选");
        add("memoryreviewactivity.back_to_tasks", "Back to tasks", "返回任务");
        add("memoryselectionview.search_memory_text_kind_or_source", "Search memory text, kind or source", "搜索记忆内容、类型或来源");
        add("memoryselectionview.show_suggestions_select_manually", "Show suggestions · select manually", "显示相关建议 · 仍需手动勾选");
        add("memoryselectionview.clear_selected_memories", "Clear selected memories", "清除已选记忆");
        add("memoryselectionview.selected", "Selected: ", "已选：");
        add("memoryselectionview.suggestions_shown_no_automatic_selecti", " · suggestions shown; no automatic selection", " · 正在显示建议，不会自动选中");
        add("sensorcontext.waiting_unavailable", "Waiting / unavailable", "等待数据 / 不可用");
        add("sensorcontext.sensor_monitoring_off_ntap_enable_sens", "Sensor monitoring off\nTap Enable sensors to start", "传感器采集已关闭\n点击“启用感知”后开始");
        add("sensorcontext.low_motion_window_estimate", "Low motion (window estimate)", "低运动（窗口规则估计）");
        add("sensorcontext.motion_detected_window_estimate", "Motion detected (window estimate)", "检测到运动（窗口规则估计）");
        add("sensorcontext.native_estimate", "Native estimate: ", "原生估计：");
        add("sensorcontext.light", "Light: ", "光照：");
        add("sensorcontext.age", " · age ", " · ");
        add("sensorcontext.s", "s", " 秒前");
        add("sensorcontext.nmotion_change_detected", "\nMotion change detected · ", "\n检测到运动状态变化 · ");
        add("sensorcontext.s_ago", "s ago", " 秒前");
        add("sensorcontext.motion", "Motion: ", "运动：");
        add("sensorcontext.battery_temp", "Battery temp: ", "电池温度：");
        add("sensorcontext.nsource_accelerometer_gyroscope", "\nSource: accelerometer + gyroscope", "\n来源：加速度计 + 陀螺仪");
        add("audit.title", "Audit log", "审计日志");
        add("audit.note", "Read-only local events. Export writes a timestamped TSV you choose.", "本机只读事件。导出会在你选择的位置写入带时间戳的 TSV。");
        add("audit.refresh", "Refresh", "刷新");
        add("audit.export", "Export TSV", "导出 TSV");
        add("audit.back", "Back", "返回");
        add("audit.empty", "No audit events yet", "暂无审计事件");
        add("audit.task", "Task", "任务");
        add("audit.exported", "Audit log exported", "审计日志已导出");
        add("audit.open", "Audit log", "审计日志");
        add("audit.diagnostics", "Export diagnostics", "导出诊断");
        add("sync.interval_button", "Every %s", "每 %s");
        add("memory.conflicts_found", "%d pending versions", "%d 个待定版本");
        add("memory.conflict_title", "Conflicting versions", "冲突版本");
        add("memory.use_this_version", "Use this version", "采用此版本");
        add("memory.conflict_resolved", "Conflict resolved", "冲突已解决");
        add("common.close", "Close", "关闭");
        add("audit.diagnostics_preview_title", "Export diagnostics?", "导出诊断？");
        add("audit.diagnostics_fields", "Fields: %s", "包含字段：%s");
        add("audit.no_crash", "No crash recorded", "没有崩溃记录");
        add("audit.choose_location", "Choose location", "选择位置");
        add("export.scope", "Archive will contain %d memories, %d tasks and %d deletion markers.", "档案将包含 %d 条记忆、%d 个任务和 %d 条删除标记。");
        add("export.scope_note", "Deletion markers travel with the archive; the destination needs the same or newer schema.", "删除标记会随档案迁移；接收方需要相同或更新的数据格式。");
        add("export.scope_title", "Export encrypted archive?", "导出加密档案？");
        add("export.continue", "Continue", "继续");
        add("audit.tsv_scope", "%d events from %s will be written.", "将写入 %d 条事件，时间范围 %s。");
        add("audit.tsv_scope_title", "Export audit log?", "导出审计日志？");
        add("pair.never_synced", "Never synced", "尚未同步");
        add("pair.sync_done", "Synced · %s changes", "已同步 · %s 条变更");
        add("pair.sync_served", "Synced", "已同步");
        add("pair.peer_offline", "Peer offline", "对端不在线");
        add("pair.sync_error", "Failed", "失败");
        add("memory.pending_badge", "%d pending", "%d 待定");
        add("memory.pending_button", "Pending versions (%d)", "待定版本（%d）");
        add("memory.pending_title", "Memories with pending versions", "有待定版本的记忆");
        add("memory.no_pending_versions", "No pending versions", "没有待定版本");
        add("cap.unknown", "Unknown capability", "未知能力");
        add("cap.demo_note", "Demo note", "示例便笺");
        add("cap.demo_status", "Device status", "设备运行状态");
        add("cap.traceweave", "Traceweave local history", "Traceweave 本机历史摘要");
        add("cap.notification", "Task notifications", "系统任务通知");
        add("cap.calendar", "Calendar draft", "系统日历待办");
        add("cap.share", "Share export", "系统分享导出");
        add("cap.remote_status", "Cross-app status", "跨应用状态");
        add("task.requesting_capability", "Requesting %s (%s)", "正在请求：%s (%s)");
        add("task.jit_banner_line", "Task \"%s\" is on step %d and requests a controlled system capability.", "任务：「%s」在步骤 %d 请求受控系统能力。");
        add("memory.calendar_default_title", "System schedule", "系统日程待办");
        add("memory.content_calendar", "【Schedule · %s】Time: %s. Related task: 「%s」", "【日程待办 · %s】时间：%s，关联任务：「%s」");
        add("memory.content_calendar_plain", "【Schedule · %s】Related task: 「%s」", "【日程待办 · %s】关联任务：「%s」");
        add("memory.content_preference", "【Preference · %s】The user tends to follow this intent when running tasks: 「%s」", "【用户偏好 · %s】用户倾向于执行任务时遵循意向：「%s」");
        add("memory.content_workflow", "【Workflow · %s】On-device pipeline for 「%s」.", "【工作流 · %s】针对「%s」的端侧流程链路。");
        add("overlay.collapse", "Collapse ▲", "收起 ▲");
        add("overlay.jit_title", "Cross-app JIT approval request", "跨应用 JIT 门禁请求");
        add("overlay.grant_five_minutes", "Grant 5 minutes", "授权 5 分钟");
        add("overlay.deny", "Deny", "拒绝");
        add("overlay.core_ready", "Core: local rule planning is ready", "核心运行：本地规则规划已就绪");
        add("overlay.live_audio", "Live audio", "实时拾音");
        add("overlay.vision", "Device vision", "真机视觉");
        add("overlay.ptt", "PTT key", "PTT 按键");
        add("overlay.open_app", "Main app", "主系统");
        add("overlay.audio_error", "Audio error: %s", "拾音异常：%s");
        add("overlay.mic_denied", "Microphone permission not granted", "麦克风权限未授予");
        add("overlay.audio_start_failed", "Failed to start audio capture", "录音启动失败");
        add("overlay.audio_hardware_failed", "Audio hardware read failure", "音频硬件读取故障");
        add("overlay.vision_error", "Vision error: %s", "视觉检测异常：%s");
        add("overlay.task_detail", "Task: %s\nStep: %s", "当前任务：%s\n当前步骤：%s");
        add("overlay.jit_prompt", "Task: %s\nCapability: %s", "任务：%s\n申请权限：%s");
        add("overlay.jit_granted", "JIT lease active (5 minutes)", "JIT 租约生效（5 分钟）");
        add("overlay.jit_denied", "JIT request denied", "JIT 授权已拒绝");
        add("overlay.stop_audio", "Stop audio", "停止拾音");
        add("overlay.intent", "Intent: %s", "意图：%s");
        add("step.read_note.title", "Read demo note", "读取示例便笺");
        add("step.read_note.desc", "Read the fixed synthetic demo note", "读取本地固定的合成示例便笺内容");
        add("step.device_status.title", "Read device status", "读取设备运行状态");
        add("step.device_status.desc", "Collect on-device offline runtime and device status", "获取端侧离线运行与设备状态");
        add("step.traceweave.title", "Read Traceweave history", "读取 Traceweave 本机历史摘要");
        add("step.traceweave.desc", "Read sensor manifold forecasts and historical samples", "读取底层传感器流形预测与历史候选样本");
        add("step.remote.title", "Read cross-app status", "读取跨应用状态");
        add("step.remote.desc", "Read cross-app status from the selected ContentProvider", "从已选取的 ContentProvider 读取跨应用状态");
        add("step.notify.title", "Send system notification", "发送系统通知");
        add("step.notify.desc", "Post task status and reminders to the Android notification shade", "向 Android 系统通知栏发送任务状态与提醒");
        add("step.calendar.title", "Create calendar event", "创建系统日历日程");
        add("step.calendar.desc", "Prepare a calendar intent and a system calendar reminder", "创建日程意图与系统日历备忘事项");
        add("step.share.title", "Export share text", "导出系统分享文本");
        add("step.share.desc", "Export text and report summaries through the system share channel", "通过系统分享渠道导出文本内容与报告摘要");
        add("step.synthesis.title", "On-device synthesis report", "端侧综合推理与报告生成");
        add("step.synthesis.desc", "Combine earlier observations into a deterministic local conclusion", "整合前序步骤观察输出，进行本地确定性推理并生成最终结论");
        add("plan.synthesis_header", "Local demo result\nTask: %s", "本地演示结果\n任务：%s");
        add("plan.synthesis_note", "\nSynthetic note read: %s", "\n读取的合成便笺：%s");
        add("plan.synthesis_step", "\n[Step %d · %s] %s", "\n[步骤 %d · %s] %s");
        add("plan.synthesis_footer", "\nOn-device analysis: %d capabilities ran under the offline guard; all data stayed on this device and no network was used.", "\n端侧推理分析：已在离线保护环境下完成 %d 项能力的受控执行与状态核对，所有数据保存在本机，未请求网络。");
        add("step.read_note.fallback_desc", "Local rule fallback: read the local note", "本地规则兜底规划：读取本地便笺");
        add("plan.local_header", "【Local rule summary】\n", "【本地规则整理结果】\n");
        add("plan.local_goal", "Goal: %s\n\n", "任务意图目标：%s\n\n");
        add("plan.local_observations", "Execution observations:\n", "执行观察数据：\n");
        add("plan.local_no_observations", "(no earlier observations)\n", "（无前序步骤观察数据）\n");
        add("plan.local_footer", "\nThe text above was assembled by local rules; it is not a language-model response.", "\n以上内容由本地规则整理；这不是语言模型生成结果。");
        add("voice.mic_granted", "Microphone permission granted", "麦克风录音权限已授予");
        add("voice.mic_required", "Microphone permission is required for live VAD capture", "需要麦克风权限以启用实时 VAD 拾音");
        add("notify.enabled", "Notifications enabled", "通知已启用");
        add("notify.denied", "Notifications denied; enable them in system settings to use the notification capability", "通知权限被拒绝；需在系统设置中开启后通知能力才可用");
        add("notify.already", "Notifications are already enabled", "通知权限已授予");
        add("voice.live", "Live audio", "实时拾音");
        add("voice.stop", "Stop audio", "停止拾音");
        add("voice.stopped_ready", "Capture stopped · 16kHz NEON SIMD standby", "拾音已停止 · 16kHz NEON SIMD 待命");
        add("voice.listening", "Capturing · 16kHz NEON continuous listening", "实时拾音中 · 16kHz NEON 持续监听");
        add("voice.rms_pocket", "RMS: %.3f | Pocket mute guard (occlusion)", "RMS: %.3f | 口袋静音保护 (遮挡防误触)");
        add("voice.rms_speech", "RMS: %.3f | ZCR: %.3f [speech detected]", "RMS: %.3f | ZCR: %.3f [检测到语音]");
        add("voice.rms_noise", "RMS: %.3f | Ambient noise mute (ZCR: %.3f)", "RMS: %.3f | 环境底噪静音 (ZCR: %.3f)");
        add("voice.capturing", "Speaking · capturing segment…", "正在讲话 · 正在捕获语音片段...");
        add("voice.segment_done", "Segment finished (%d samples) · intent: %s", "语音结束 (%d 采样) · 识别意图: %s");
        add("voice.intent", "Voice intent: %s", "识别语音意图: %s");
        add("voice.error", "Capture error: %s", "拾音错误: %s");
        add("archive.export_cancelled", "Export cancelled", "导出已取消");
        add("archive.import_cancelled", "Import cancelled", "导入已取消");
        add("task.none_active", "No active tasks", "还没有任务");
        add("task.jit_title", "Pending approval (JIT gate)", "待办授权提醒（JIT 安全门禁）");
        add("task.jit_grant_all", "Grant 5 minutes and continue", "一键授权 5 分钟并继续");
        add("task.jit_reject", "Reject and cancel task", "拒绝并取消任务");
        add("memory.none_matching", "No matching memories", "没有匹配的记忆");
        add("memory.none_yet", "No memories yet", "还没有记忆");
        add("task.verified", "Verified", "已验证");
        add("task.no_synthesis_source", "No synthesis source available", "没有可用的合成内容来源");
        add("settings.recovered_jobs", "Restored %d scheduled job(s); task records are unchanged.", "已恢复 %d 条本地任务调度；任务记录保持不变。");
        add("cap.received_once", "Received a temporary one-shot read for this task", "已为此任务接收单条合成内容的临时读取权");
        add("cap.not_received", "Cross-app content access not accepted", "未接收跨应用内容授权");
        add("ui.switched_english", "Switched to English interface", "已切换为中文界面");
        add("task.plan_header", "Dynamic plan (%d steps)", "动态执行计划（共 %d 步）");
        add("task.progress_line", "Progress: %d / %d steps (%d%%)", "执行进度：已完成 %d / %d 步 (%d%%)");
        add("task.submitted_to_scheduler", "Task handed to the Android scheduler", "任务已提交给 Android 后台调度");
        add("cap.reading", "Reading the authorized local capability…", "正在读取授权的本机能力…");
        add("cap.read_done", "Local capability read completed", "本机能力读取完成");
        add("cap.read_failed", "Local capability read failed", "本机能力读取失败");
        add("cap.revoked", "%s grant revoked", "%s授权已撤销");
        add("cap.none", "No active grant for %s", "当前没有有效的%s授权");
        add("cap.remote_expired", "The cross-app read grant expired; reopen Agent OS", "跨应用临时读取权已过期，请重新打开 Agent OS");
        add("task.delete_title", "Delete task record?", "删除任务记录？");
        add("task.delete_body", "Deleting removes the task and saves a deletion marker so older archives cannot bring it back. The audit trail is append-only: it keeps the history and adds a deletion event.", "删除会移除任务本身并保存删除标记，阻止旧档案重新导入这条任务。审计记录只追加不删除：历史保留，并新增一条删除事件。");
        add("task.delete_keep", "Keep", "保留");
        add("task.delete_confirm", "Delete", "删除");
        add("archive.passphrase_new", "New archive passphrase", "新建档案口令");
        add("archive.passphrase_again", "Repeat passphrase", "再次输入口令");
        add("archive.passphrase_note", "Use and keep a passphrase of at least 12 characters. This archive can only be opened by this version of Traceweave or a later one.",
            "请使用至少 12 个字符的长口令，并妥善保存。此档案只能由当前版本或更高版本的 Traceweave 打开。");
        add("archive.export_title", "Encrypted export", "加密导出");
        add("archive.choose_location", "Choose location", "选择保存位置");
        add("archive.passphrase_mismatch", "The two passphrases do not match", "两次输入的口令不一致");
        add("archive.retry_export", "Encrypt and save", "加密并保存");
        add("archive.retry_note", "The activity was recreated, so the passphrase must be entered again.", "界面已重建，请重新输入口令。");
        add("archive.passphrase_short", "The passphrase needs at least 12 characters", "口令至少需要 12 个字符");
        add("archive.picking_location", "Choose where to save the archive", "请选择档案保存位置");
        add("archive.no_save_location", "No system file saver is available", "系统没有可用的文件保存位置");
        add("archive.picking_file", "Choose an Agent OS archive", "请选择 Agent OS 加密档案");
        add("archive.no_picker", "No system file picker is available", "系统没有可用的文件选择器");
        add("archive.encrypting", "Encrypting and saving the archive…", "正在加密并保存档案…");
        add("archive.cannot_open_target", "Cannot open the chosen location", "无法打开所选保存位置");
        add("archive.saved", "Encrypted archive saved", "加密档案已保存");
        add("archive.export_failed", "Export failed", "导出失败");
        add("archive.unlocking", "Unlocking and verifying the archive…", "正在解密并校验档案…");
        add("archive.cannot_open_file", "Cannot open the chosen archive", "无法打开所选档案");
        add("archive.importing", "Merging the archive…", "正在合并档案…");
        add("sensor.stop", "Stop sensing", "停止感知");
        add("sensor.start", "Enable sensing", "启用感知");
        add("common.operation_failed", "Operation failed", "操作失败");
        add("ui.thermal_detail", "100%% offloaded to CPU NEON (%d ops, GPU=%d, TPU=%d) · shed delay %d ms", "100%% 卸载至 CPU NEON (%d ops, GPU=%d, TPU=%d) · 避险延迟 %d ms");
        add("cap.step_line_remaining", "Capability: %s · Grant remaining ~%d min", "能力标识：%s · 授权剩余约 %d 分钟");
        add("cap.step_line_none", "Capability: %s · Not granted", "能力标识：%s · 尚未授权");
        add("sensor.save_as_memory", "Save as memory", "保存为记忆");
        add("task.start_first", "Start your first task", "新建第一个任务");
        add("ui.status", "Status", "状态");
        add("ui.daemon_disabled_body", "The background daemon is intentionally off in this build; tasks run inside the app process and only when you start them.", "此版本有意关闭后台守护进程；任务只在应用进程内、且由你启动时执行。");
        add("summary.line", "%d memories · %d tasks", "%d 条记忆 · %d 个任务");
        add("summary.peers", "Sync: %d paired devices", "同步：%d 台已配对设备");
        add("ui.diagnostics_closed", "Diagnostics ▸", "诊断 ▸");
        add("ui.diagnostics_open", "Diagnostics ▾", "诊断 ▾");
        add("ui.chinese", "Chinese", "中文");
        add("ui.english", "English", "英文");
        add("task.advanced_closed", "Advanced capability controls ▸", "高级能力控制 ▸");
        add("task.advanced_open", "Advanced capability controls ▾", "高级能力控制 ▾");
        add("task.running_step", "Running step %d/%d: %s", "正在执行第 %d/%d 步：%s");
        add("task.elapsed", "elapsed %s", "已用 %s");
        add("onboarding.title", "Start here", "从这里开始");
        add("onboarding.line1", "1. Describe a goal below and submit it.", "1. 在下方描述一个目标并提交。");
        add("onboarding.line2", "2. Approve each capability the task asks for, for five minutes at a time.", "2. 任务请求的能力逐项授权，每次五分钟。");
        add("onboarding.line3", "3. Everything stays on this device and shows up in the audit log.", "3. 所有数据留在本机，并可在审计日志中查看。");
        add("memory.group_header", "%s (%d)", "%s（%d）");
        add("memory.kind_preference", "Preference", "偏好");
        add("memory.kind_fact", "Fact", "事实");
        add("memory.kind_workflow", "Workflow", "工作流");
        add("task.filter_all", "All", "全部");
        add("task.filter_active", "Active", "进行中");
        add("task.filter_waiting", "Waiting", "待授权");
        add("task.filter_done", "Done", "已结束");
        add("task.search_hint", "Search tasks...", "搜索任务...");
        add("task.none_matching", "No matching tasks", "没有匹配的任务");
        add("model.guide_title", "First install, three steps", "首次安装：三步");
        add("model.guide_step1", "1. Download one supported model file on a computer.", "1. 在电脑上下载一个受支持的模型文件。");
        add("model.guide_step2", "2. Copy it to the phone (USB or Downloads). Nothing is fetched by this app.", "2. 用数据线或下载目录把文件传到手机；本应用不会自行下载。");
        add("model.guide_step3", "3. Tap Choose model file below; the app verifies the checksum before use.", "3. 点下方「选择模型文件」导入，应用会先校验再使用。");
        add("model.supported_title", "Supported models", "受支持的模型");
        add("model.supported_note", "verified by checksum", "按校验和验证");
        add("taskdetail.back", "Back", "返回");
        add("taskdetail.missing", "This task no longer exists.", "该任务已不存在。");
        add("taskdetail.steps", "Steps", "执行步骤");
        add("taskdetail.audit", "Audit for this task", "本任务审计");
        add("taskdetail.no_audit", "No audit entries yet.", "还没有审计记录。");
        add("model.open_download_page", "Open downloads", "打开下载页");
        add("model.no_browser", "No browser available to open the download page.", "没有可用的浏览器打开下载页。");
        add("model.import_progress", "Importing %d / %d MB (%d%%)", "正在导入 %d / %d MB（%d%%）");
        add("model.import_copied_mb", "Imported %d MB", "已导入 %d MB");
        add("audit.filter_all", "All", "全部");
        add("audit.filter_task", "Tasks", "任务");
        add("audit.filter_memory", "Memories", "记忆");
        add("audit.filter_sync", "Sync", "同步");
        add("audit.search_hint", "Search events or task id...", "搜索事件或任务 ID...");
        add("audit.count", "%d events shown", "显示 %d 条");
        add("memory.kind_all", "All types", "全部类型");
        add("step.status.pending", "Pending", "待处理");
        add("step.status.running", "Running", "执行中");
        add("step.status.awaiting_grant", "Awaiting grant", "等待授权");
        add("step.status.done", "Done", "已完成");
        add("step.status.failed", "Failed", "失败");
        add("step.status.draft_ready", "Draft ready", "草稿就绪");
        add("step.status.handed_off", "Handed off", "已交给系统");
        add("step.status.outcome_unknown", "Outcome unknown", "结果未知");
        add("step.status.cancelled", "Cancelled", "已取消");
        add("audit.event.task_created", "Task created", "任务已创建");
        add("audit.event.plan_generated.arg", "Plan generated (%s steps)", "已生成计划（%s 步）");
        add("audit.event.local_rule_planning_started", "Local rule planning started", "开始本地规则规划");
        add("audit.event.local_rule_planning_completed", "Local rule planning finished", "本地规则规划完成");
        add("audit.event.status_active", "Task started", "任务开始执行");
        add("audit.event.status_completed", "Task completed", "任务已完成");
        add("audit.event.status_cancelled", "Task cancelled", "任务已取消");
        add("audit.event.status_paused", "Task paused", "任务已暂停");
        add("audit.event.task_waiting_for_user.arg", "Waiting for your approval (%s)", "等待你授权（%s）");
        add("audit.event.executor_step_1_started", "Step 1 started", "第 1 步开始");
        add("audit.event.executor_step_2_started", "Step 2 started", "第 2 步开始");
        add("audit.event.capability_granted.arg", "Capability granted: %s", "已授权能力：%s");
        add("audit.event.capability_denied.arg", "Capability denied: %s", "已拒绝能力：%s");
        add("audit.event.capability_revoked.arg", "Capability revoked: %s", "已撤销能力：%s");
        add("audit.event.memory_created", "Memory saved", "已保存记忆");
        add("audit.event.memory_deleted", "Memory deleted", "已删除记忆");
        add("audit.event.memory_revised", "Memory revised", "已修改记忆");
        add("audit.event.sync_applied.arg", "Sync applied: %s", "同步已应用：%s");
        add("audit.event.pair_created", "Device paired", "已配对设备");
        add("audit.event.pair_revoked", "Pairing revoked", "已撤销配对");
        add("audit.event.memory_other", "Memory event: %s", "记忆事件：%s");
        add("audit.event.sync_other", "Sync event: %s", "同步事件：%s");
        add("audit.event.task_other", "Task event: %s", "任务事件：%s");
        add("audit.integrity_broken", "Tamper check: row %d does not match its hash chain", "防篡改校验：第 %d 条与哈希链不一致");
        add("audit.integrity_unknown", "Tamper check unavailable", "无法执行防篡改校验");
        add("audit.integrity_anchored", "Tamper check: chain intact across %d events and confirmed by the device key",
            "防篡改校验：%d 条事件链完整，并已由设备密钥确认");
        add("archive.audit_mismatch", "The archive's audit rows do not match its declared chain head; the file was altered.", "档案内的审计记录与其声明的链头不一致，文件可能被改动过。");
        add("archive.export_head", "Audit head at export: %s (%d events). Keep it somewhere outside this device to prove the history later.", "导出时的审计链头：%s（共 %d 条）。把它保存在本机之外，日后可用于证明历史未被改写。");
        add("crash.history_button", "Crash history (%d)", "崩溃历史（%d）");
        add("crash.history_title", "Crash history", "崩溃历史");
        add("crash.history_empty", "No crashes recorded on this device.", "本机没有记录到崩溃。");
        add("crash.history_note", "Kept on this device only; never uploaded. Clear it once you no longer need it.", "仅保存在本机，从不上传。不需要时可以清除。");
        add("crash.history_clear", "Clear", "清除");
        add("crash.history_cleared", "Crash history cleared", "崩溃历史已清除");
        add("sync.auto_never", "Background sync: never ran", "后台同步：尚未运行");
        add("sync.auto_last", "Background sync last result: %s", "后台同步上次结果：%s");
        add("audit.event.sync_auto_skipped.arg", "Background sync skipped: %s", "后台同步跳过：%s");
        add("audit.event.sync_auto_completed.arg", "Background sync finished: %s", "后台同步完成：%s");
        add("audit.event.sync_auto_failed.arg", "Background sync failed: %s", "后台同步失败：%s");
        add("audit.event.sync_auto_error.arg", "Background sync error: %s", "后台同步出错：%s");
        add("audit.integrity_anchor_problem", "Tamper check failed (%s). Rows were removed, changed or rolled back. Nothing is recorded until you accept this.",
            "防篡改校验失败（%s）。有记录被删除、修改或回退。在你确认之前不会再写入任何记录。");
        add("audit.rebuild_anchors", "Accept and continue recording",
            "确认并继续记录");
        add("audit.rebuild_done", "Recording continues after %d existing events",
            "已从现有 %d 条事件之后继续记录");
        add("audit.rebuild_failed", "Recording could not be resumed: the device key is not available",
            "无法恢复记录：设备密钥不可用");
        add("overlay.channel_name", "Floating capsule", "悬浮胶囊");
        add("overlay.channel_description", "Keeps the capsule running while you use other apps.", "在你使用其他应用时保持胶囊运行。");
        add("overlay.channel_title", "Traceweave capsule is running", "Traceweave 胶囊运行中");
        add("overlay.channel_text", "Tap to open Traceweave; hide the capsule from the diagnostics hub.", "点按回到 Traceweave；可在诊断面板隐藏胶囊。");
        add("settings.unreadable_rows", "%d records cannot be decrypted on this device (the Keystore key does not travel with a copied database).", "有 %d 条记录在本机无法解密（Keystore 密钥不会随数据库一起迁移）。");
        add("settings.reset_database", "Reset local database", "重置本地数据库");
        add("settings.reset_database_confirm", "This deletes the local tasks, memories and audit trail. Export an archive first if you still have a device that can read them. Continue?", "这会删除本机任务、记忆与审计记录。如果还有能读取它们的设备，请先导出档案。继续吗？");
        add("pair.type_code", "Type the 6-digit code shown on the other device", "输入对端显示的 6 位码");
        add("summary.unreadable", "%d records cannot be decrypted on this device", "本机有 %d 条记录无法解密");
        add("settings.migration_note", "Moving to a new device: export an encrypted archive here and import it on the new device. Backups and device transfer are excluded because the Keystore key does not leave this phone.", "换机请在这里导出加密档案，再在新设备导入。系统备份与设备迁移被排除，因为 Keystore 密钥不会离开本机。");
        add("audit.imported_marker", "[imported] ", "[导入] ");
        add("audit.baseline_rebuilt", "Note: the trail was started again at least once on this device. Events before that point are not proven.",
            "注意：本机的审计记录至少重新起始过一次，此前的事件无法证明完整。");
        add("memorydetailpanel.previous_versions", "Previous versions (%d)", "历史版本（%d）");
        add("memorydetailpanel.restore_version", "Restore this version", "恢复此版本");
        add("memorydetailpanel.version_restored", "Version restored", "已恢复该版本");
        add("agents.channel_name", "Agent connections", "Agent 连接");
        add("agents.connected_title", "An agent connected: %s", "已连接 Agent：%s");
        add("agents.connected_text", "Signer %s…; review or revoke it in settings", "签名 %s…；可在设置中审查或撤销");
        add("settings.section_agents", "Connected agents", "已连接的 Agent");
        add("settings.revoke_agent", "Revoke", "撤销");
        add("settings.agent_revoked", "Agent revoked and its grants cleared", "已撤销该 Agent 并清除其授权");
        add("export.audit_trimmed", "Audit rows: %d. Only the newest %d travel with this archive; older events stay on this device.", "审计记录 %d 条，本档案只携带最新 %d 条；更早的事件仍保留在本机。");
        add("settings.section_about", "About and licence", "关于与许可");
        add("settings.source_line", "Source: %s", "源码：%s");
        add("settings.source_button", "Source (AGPL section 13)", "源码（AGPL 第 13 条）");
        add("settings.source_unavailable", "No browser is available to open the source link", "没有可用于打开源码链接的浏览器");
        add("sync.wait_peer", "Wait for peer", "等待对端");
        add("sync.now", "Sync now", "同步现在");
        add("sync.auto", "Automatic sync while the app is open", "应用打开时自动同步");
        add("sync.enable_title", "Enable automatic sync?", "启用自动同步？");
        add("sync.enable_message", "Only while the app is open, and only with paired devices. No background service is started.",
            "仅在应用打开时、且只对已配对设备尝试；不会启动后台常驻服务。");
        add("common.enable", "Enable", "启用");
        add("common.cancel", "Cancel", "取消");
        add("pair.title", "Pair a device", "配对新设备");
        add("pair.address_hint", "Address of the waiting device, e.g. 192.168.0.25:47961",
            "等待方的地址，如 192.168.0.25:47961");
        add("pair.find", "Find on this network", "局域网发现");
        add("pair.wait", "Wait for the other device", "等待对方设备");
        add("pair.connect", "Connect to address", "连接此地址");
        add("pair.compare", "Compare the code", "核对确认码");
        add("pair.confirm", "Pair", "确认配对");
        add("pair.done", "Device paired", "设备已配对");
        add("taskcenter.open", "Open", "打开");
        add("taskcenter.actions", "Actions", "更多操作");
        add("taskcenter.pause", "Pause", "暂停");
        add("taskcenter.resume", "Resume", "恢复执行");
        add("taskcenter.cancel", "Cancel task", "取消任务");
        add("taskcenter.refresh", "Refresh", "刷新");
        add("taskcenter.back", "Back", "返回");
        add("taskcenter.all", "All tasks", "全部任务");
        add("taskcenter.empty", "No tasks in this group", "此分组暂无任务");
        add("taskcenter.heading", "Task center", "任务中心");
        add("taskcenter.note", "Cloud approvals expire with the process; recovery never repeats a file write.",
            "云请求授权不跨进程保留；恢复只核验，不重复写入。");
        add("settings.api_key_again", "The stored API key cannot be used for this endpoint. Enter it again.",
            "已保存的 API Key 无法用于此端点，请重新输入。");
        add("settings.api_key_kept", "A key is stored; leave empty to keep it",
            "已保存密钥；留空则保持不变");
        add("settings.api_key_remove", "Remove the stored API key",
            "删除已保存的 API Key");
        add("settings.api_key_not_moved", "Saved. The API key was bound to the old endpoint and was removed; enter it again for the new one.",
            "已保存。原 API Key 绑定在旧端点上，已被移除；请为新端点重新输入。");
        add("audit.blocked", "The audit trail does not match its anchor (%s). Open the audit page to review it; until then nothing is changed.",
            "审计记录与其锚点不一致（%s）。请打开审计页面核查；在此之前不会做任何更改。");
        add("audit.rebuild_confirm", "The existing rows stay as they are, but nothing proves that they are complete. The reason is recorded. Continue?",
            "现有记录保持不变，但无法证明其完整。原因会被记录。是否继续？");
        add("archive.legacy_title", "Open an old archive?",
            "打开旧格式档案？");
        add("archive.legacy_message", "This archive uses the old format %d with weaker protection against password guessing. Open it only if you made it yourself. The import is marked in the audit trail; export a new archive afterwards.",
            "此档案使用旧格式 %d，对口令猜测的防护较弱。仅在它由你本人创建时才打开。导入会在审计记录中标注；之后请重新导出新档案。");
        add("archive.legacy_open", "Open old format",
            "打开旧格式");
        add("pair.how", "Start waiting on one device and connect from the other. Each shows six digits; type them on the other one.",
            "在一台设备上开始等待，再从另一台连接。两台设备各显示六位数字，请在对方设备上输入。");
        add("pair.this_code", "This device: %s",
            "本机：%s");
        add("pair.code_note", "Type these digits on the other device, and its digits here. The two codes are different.",
            "请把以上数字输入对方设备，并在此输入对方显示的数字。两组数字不同。");
        add("pair.code_wrong", "Wrong code. Attempts left: %d",
            "数字不正确。剩余次数：%d");
        add("pair.code_six", "Enter all six digits",
            "请输入完整的六位数字");
        add("pair.damaged", "Stored key damaged: revoke it and pair again",
            "保存的密钥已损坏：请撤销后重新配对");
        add("pair.dropped_title", "Pair your devices again",
            "请重新配对设备");
        add("pair.dropped_message", "This version uses a new pairing method. %d old pairing(s) were removed; pair each device again. Your tasks and memories are unchanged.",
            "此版本采用新的配对方式，已移除 %d 个旧配对，请重新配对每台设备。你的任务和记忆不受影响。");
        add("identity.damaged_title", "Device identity damaged",
            "设备身份已损坏");
        add("identity.damaged_message", "A part of this device's key is missing. You can create a new identity, but all pairings are removed and every device must be paired again.",
            "本机密钥的一部分已丢失。你可以创建新身份，但所有配对都会被移除，每台设备都要重新配对。");
        add("identity.replace", "Create new identity",
            "创建新身份");
        add("identity.replacing", "Creating a new identity…",
            "正在创建新身份…");
        add("identity.replaced", "New identity created. Pair your devices again.",
            "已创建新身份，请重新配对设备。");
        add("sync.busy", "A pairing or sync session is already running",
            "已有配对或同步正在进行");
        add("sync.connecting", "Connecting…",
            "正在连接…");
        add("sync.address_title", "Address of the other device",
            "对方设备的地址");
        add("sync.address_hint", "e.g. 192.168.0.25",
            "例如 192.168.0.25");
        add("sync.address_invalid", "Enter an IPv4 address such as 192.168.0.25",
            "请输入 IPv4 地址，例如 192.168.0.25");
        add("sync.reason.untrusted", "Refused: this is not the paired device",
            "已拒绝：这不是已配对的设备");
        add("sync.reason.handshake", "Refused: the secure connection could not be set up",
            "已拒绝：无法建立安全连接");
        add("sync.reason.proof", "Refused: the other device could not prove its identity",
            "已拒绝：对方无法证明其身份");
        add("sync.reason.protocol", "Refused: the other device uses another version or sent invalid data",
            "已拒绝：对方版本不同或发送了无效数据");
        add("sync.reason.limit", "Refused: too much data for one session",
            "已拒绝：单次会话的数据过多");
        add("sync.reason.code", "Pairing refused: the codes do not match",
            "配对已拒绝：确认码不一致");
        add("sync.reason.timeout", "No answer in time",
            "等待超时");
        add("sync.reason.network", "Network error: check the address and that both devices are on the same network",
            "网络错误：请检查地址，并确认两台设备在同一网络");
        add("sync.reason.closed", "The other device closed the connection",
            "对方关闭了连接");
        add("sync.reason.cancelled", "Cancelled",
            "已取消");
        add("sync.reason.handler", "This device could not answer the request",
            "本机无法响应该请求");
        add("sync.reason.argument", "Invalid address or setting",
            "地址或设置无效");
        add("sync.reason.key", "The key of this device could not be used",
            "无法使用本机密钥");
        add("sync.reason.identity_damaged", "The identity of this device is damaged",
            "本机身份已损坏");
        add("sync.reason.identity_missing", "This device has no identity yet; pair a device first",
            "本机尚无身份，请先配对设备");
        add("sync.reason.audit", "The audit trail needs your review before anything can be synced",
            "审计记录需要你先核查，之后才能同步");
        add("sync.reason.revoked", "Refused: this device was removed from the paired devices",
            "已拒绝：该设备已从配对列表中移除");
        add("sync.reason.too_large", "Too much to sync: one session carries at most 500 records and 1 MiB. Deleted memories and open conflicts count as records too. Nothing was changed. Use an encrypted archive instead.",
            "同步内容过多：每次会话最多 500 条记录、1 MiB。已删除的记忆和未解决的冲突也计为记录。双方数据都未改动，请改用加密档案。");
        add("sync.reason.closed_late", "The other device ended the session and sent no reason. The records of both devices together may be too many: one sync carries at most 500 records and 1 MiB, and deleted memories and open conflicts count too. The other device shows the reason. If it is the limit, use an encrypted archive instead.",
            "对方设备结束了会话，未说明原因。可能是两台设备的记录合计过多：每次同步最多 500 条记录、1 MiB，已删除的记忆和未解决的冲突也计算在内。具体原因请查看对方设备；若为超限，请改用加密档案。");
        add("pair.sync_closed_late", "Ended by the other device, maybe over the sync limit",
            "被对方设备结束，可能超出同步上限");
        add("store.busy", "The local data is in use right now. Open this page again in a moment.",
            "本机数据正在使用中，请稍后重新打开此页面。");
        add("sync.reason.invalid_records", "Refused: the other device sent invalid records. None of them was stored.",
            "已拒绝：对方设备发来了无效记录，未保存其中任何一条。");
        add("pair.sync_too_large", "Too much for one sync",
            "超出单次同步上限");
        add("export.left_out", "%d damaged or invalid records cannot be exported and will be missing in the archive. They stay on this device.",
            "有 %d 条损坏或无效的记录无法导出，档案中将缺少它们。这些记录仍保留在本机。");
        add("archive.incomplete", "This archive is incomplete: the exporting device left out %d damaged or invalid records.",
            "此档案不完整：导出设备略去了 %d 条损坏或无效的记录。");
        add("export.audit_rows_unverified", "Warning: the audit trail on this device has entries that were changed or cannot be verified. Of %d entries only the newest %d, which still fit together, go into the archive. This export is no proof of the history.",
            "警告：本机审计记录中有条目被改动过或无法验证。共 %d 条，只有仍能相互衔接的最新 %d 条会写入档案。本次导出不能证明历史未被改写。");
        add("export.audit_anchor_broken", "Warning: the audit trail does not match the device key on this device: entries were removed, changed or rolled back, or the key gave no answer. The archive says so. This export is no proof of the history.",
            "警告：审计记录与本机设备密钥不符：条目可能被删除、改动或回退，或密钥没有响应。档案会注明这一点。本次导出不能证明历史未被改写。");
        add("archive.audit_none", "Checked on this device: the archive carries no audit history.",
            "本机校验：档案不含审计历史。");
        add("archive.audit_unverified", "Checked on this device: the audit history in the archive cannot be verified.",
            "本机校验：无法验证档案中的审计历史。");
        add("archive.audit_from_start", "Checked on this device: the %d audit entries in the archive fit together from the first one.",
            "本机校验：档案中的 %d 条审计记录自首条起相互衔接。");
        add("archive.audit_later_part", "Checked on this device: the %d audit entries in the archive fit together, but earlier ones are missing.",
            "本机校验：档案中的 %d 条审计记录相互衔接，但缺少更早的记录。");
        add("archive.stated_size_limit", "The exporting device says: its trail has %d entries, and the older ones were left out because of the size limit.",
            "导出设备声明：其审计记录共 %d 条，较早的因大小限制未包含在内。");
        add("archive.stated_rows_unverified", "The exporting device says: its trail of %d entries was changed or cannot be verified. The history before the entries in this archive is not proven.",
            "导出设备声明：其审计记录共 %d 条，其中有条目被改动过或无法验证。本档案所含记录之前的历史未经证实。");
        add("archive.stated_anchor_broken", "The exporting device says: its trail did not match its device key. The history in this archive is not proven.",
            "导出设备声明：其审计记录与设备密钥不符。本档案中的历史未经证实。");
        add("archive.stated_cut", "The exporting device says: its trail has %d entries and was cut; it gives no reason.",
            "导出设备声明：其审计记录共 %d 条且已被截断，未说明原因。");
        add("archive.local_damaged", "This copy is damaged and can no longer be opened. The archive copy can replace it.",
            "此副本已损坏，无法再打开。可用档案中的副本替换。");
        add("archive.damaged_tasks", "%d tasks on this device are damaged and can no longer be opened. The copies from the archive will replace them; newer progress is lost.",
            "本机有 %d 个任务已损坏，无法再打开，将由档案中的副本替换；较新的进度会丢失。");
        add("audit.event.task_restored_from_archive", "Damaged task replaced by its copy from an archive",
            "损坏的任务已由档案中的副本替换");
        add("archive.readback_failed", "The new archive could not be opened again, so it was not saved. Please try the export again.",
            "新档案无法重新打开，因此未保存。请再次尝试导出。");
        add("upgrade.title", "Upgrading local storage",
            "正在升级本地存储");
        add("upgrade.running", "Your tasks and memories are being sealed again and checked. This can take a few minutes. Please keep the app open.",
            "正在重新加密并核对你的任务和记忆，可能需要几分钟。请不要关闭应用。");
        add("upgrade.failed", "The upgrade did not finish. Your old data was kept unchanged. Try again; restarting the phone can help.",
            "升级未完成，旧数据保持不变。请重试，重启手机可能有帮助。");
        add("upgrade.key_missing", "The key of your old data was not found, so %d stored records cannot be opened now. This can be a temporary error of the key store: try again or restart the phone first. Your old data was kept unchanged.",
            "找不到旧数据的密钥，目前无法打开 %d 条已保存的记录。这可能是密钥库的临时故障：请先重试或重启手机。旧数据保持不变。");
        add("upgrade.retry", "Try again",
            "重试");
        add("upgrade.accept_loss", "Continue without these records",
            "放弃这些记录并继续");
        add("upgrade.accept_loss_confirm", "Continue only if the key is really gone. %d records stay in the database, but you may never be able to read them again. The audit trail records your choice.",
            "仅当密钥确实已丢失时才继续。%d 条记录会留在数据库中，但你可能再也无法读取。你的选择会写入审计记录。");
        add("audit.event.archive_export_incomplete.arg", "Archive exported without damaged records (%s)",
            "已导出档案，但不含损坏记录（%s）");
        add("audit.event.storage_key_loss_accepted.arg", "Upgrade continued without the old storage key (%s)",
            "在缺少旧存储密钥的情况下继续升级（%s）");
        add("sync.reason.internal", "The session failed",
            "会话失败");
        add("audit.event.sync_session_accepted.arg", "Session accepted: %s",
            "会话已接受：%s");
        add("audit.event.sync_session_rejected.arg", "Session rejected: %s",
            "会话被拒绝：%s");
        add("audit.event.sync_session_failed.arg", "Session failed: %s",
            "会话失败：%s");
        add("audit.event.sync_session_refused.arg", "Connections refused: %s",
            "已拒绝的连接：%s");
        add("audit.event.pairings_dropped.arg", "Old pairings removed by the upgrade: %s",
            "升级移除的旧配对：%s");
        add("audit.event.device_identity_replaced.arg", "Device identity replaced (%s)",
            "设备身份已更换（%s）");
        add("audit.event.audit_anchor_migrated.arg", "Audit anchor upgraded; earlier rows: %s",
            "审计锚点已升级；此前记录：%s");
        add("audit.event.audit_anchors_rebuilt.arg", "Audit trail accepted by the user after: %s",
            "用户在以下问题后确认审计记录：%s");
        add("audit.event.audit_history_missing", "An earlier audit trail was missing when the database was created",
            "创建数据库时发现先前的审计记录缺失");
        add("audit.event.storage_upgraded.arg", "Local storage upgraded (%s)",
            "本地存储已升级（%s）");
        add("audit.event.archive_imported.arg", "Archive imported (%s)",
            "已导入档案（%s）");
        add("audit.event.archive_imported_legacy.arg", "Archive in an old format imported (%s)",
            "已导入旧格式档案（%s）");
        add("settings.note_export", "Local data is exported only on demand. Import merges by ID; tombstones win.",
            "本机数据仅在你选择时导出。导入时按 ID 合并，删除墓碑优先。");
    }

    private T() {}

    /** True when the key exists; lets callers fall back instead of throwing. */
    public static boolean has(String key) {
        return STRINGS.containsKey(key);
    }

    public static String format(String key, boolean english, Object... args) {
        return String.format(java.util.Locale.ROOT, s(key, english), args);
    }

    public static String s(String key, boolean english) {
        String[] pair = STRINGS.get(key);
        if (pair == null) throw new IllegalStateException("Unknown string key: " + key);
        return pair[english ? 0 : 1];
    }

    /** Proper nouns that are legitimately identical in both languages. */
    private static final java.util.Set<String> SAME_IN_BOTH = new java.util.HashSet<>(
        java.util.Arrays.asList("memory.source_traceweave", "ui.app_title"));

    /** Keys whose two languages are identical or empty; used by the host test. */
    static Map<String, String> audit() {
        Map<String, String> problems = new LinkedHashMap<>();
        for (Map.Entry<String, String[]> entry : STRINGS.entrySet()) {
            String[] pair = entry.getValue();
            if (pair[0].isEmpty() || pair[1].isEmpty()
                || (pair[0].equals(pair[1]) && !SAME_IN_BOTH.contains(entry.getKey())))
                problems.put(entry.getKey(), pair[0] + " / " + pair[1]);
        }
        return problems;
    }

    static int size() {
        return STRINGS.size();
    }
}
