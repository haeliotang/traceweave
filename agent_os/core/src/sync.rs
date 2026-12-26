// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Content of one device-to-device merge, and the merge itself (see `AgentStore`).
//!
//! No encryption and no transport here: devices exchange data only through `agent_os/sync`.

use serde::{Deserialize, Serialize};
use crate::memory::MemoryRecord;
use crate::store::AgentStore;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TombstoneRecord {
    pub id: String,
    pub deleted_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncPayload {
    pub device_id: String,
    pub timestamp: i64,
    pub memories: Vec<MemoryRecord>,
    pub tombstones: Vec<TombstoneRecord>,
    #[serde(default)]
    pub tasks: Vec<crate::task::Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MergeStats {
    pub imported_memories: usize,
    pub updated_memories: usize,
    pub applied_tombstones: usize,
    pub skipped_records: usize,
    pub imported_tasks: usize,
    pub updated_tasks: usize,
}

/// Everything a peer needs to merge: live memories, tombstones and tasks.
pub fn export_payload(store: &AgentStore, device_id: &str, timestamp: i64) -> Result<SyncPayload, String> {
    let tombstones = store.list_memory_tombstones().map_err(|e| e.to_string())?
        .into_iter()
        .map(|(id, deleted_at)| TombstoneRecord { id, deleted_at })
        .collect();
    Ok(SyncPayload {
        device_id: device_id.to_string(),
        timestamp,
        memories: store.list_memories().map_err(|e| e.to_string())?,
        tombstones,
        tasks: store.list_tasks().map_err(|e| e.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now_millis() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
    }

    #[test]
    fn test_sync_import_preserves_distinct_memories_from_same_source() {
        let source = AgentStore::open_in_memory().unwrap();
        let first = source.create_or_update_memory(
            "fact", "first fact", "user", "first", "topic-first", 10,
        ).unwrap();
        let second = source.create_or_update_memory(
            "preference", "second preference", "user", "second", "topic-second", 20,
        ).unwrap();

        let package = export_payload(&source, "source-device", 50).unwrap();
        let target = AgentStore::open_in_memory().unwrap();
        target.import_sync_payload(&package).unwrap();

        let memories = target.list_memories().unwrap();
        assert_eq!(memories.len(), 2);
        assert!(memories.iter().any(|memory| memory.id == first.id && memory.content == first.content));
        assert!(memories.iter().any(|memory| memory.id == second.id && memory.content == second.content));
    }

    #[test]
    fn test_sync_import_applies_memory_tombstone_before_content() {
        let store = AgentStore::open_in_memory().unwrap();
        let memory = store.create_or_update_memory(
            "fact", "deleted fact", "user", "", "topic-deleted", 10,
        ).unwrap();
        let payload = SyncPayload {
            device_id: "source-device".to_string(),
            timestamp: 20,
            memories: vec![MemoryRecord {
                id: memory.id.clone(),
                kind: memory.kind.clone(),
                content: memory.content.clone(),
                source: memory.source.clone(),
                source_reference: memory.source_reference.clone(),
                created_at: memory.created_at,
                updated_at: memory.updated_at,
            }],
            tombstones: vec![TombstoneRecord { id: memory.id.clone(), deleted_at: 20 }],
            tasks: Vec::new(),
        };

        let stats = store.import_sync_payload(&payload).unwrap();

        assert_eq!(stats.applied_tombstones, 1);
        assert_eq!(stats.skipped_records, 1);
        assert!(store.list_memories().unwrap().is_empty());

        let package = export_payload(&store, "target-device", 50).unwrap();
        let replica = AgentStore::open_in_memory().unwrap();
        replica.import_sync_payload(&package).unwrap();
        assert_eq!(replica.list_memory_tombstones().unwrap(), vec![(memory.id, 20)]);
    }

    #[test]
    fn failed_import_rolls_back_prior_deletion() {
        let target = AgentStore::open_in_memory().unwrap();
        let original = target.create_or_update_memory("fact", "synthetic original", "user", "", "topic", 10).unwrap();
        target.fail_sync_memory_insert_for_test().unwrap();
        let mut incoming = original.clone();
        incoming.id = "synthetic-new-memory".to_string();
        let payload = SyncPayload {
            device_id: "synthetic-source".to_string(), timestamp: 30,
            memories: vec![incoming],
            tombstones: vec![TombstoneRecord { id: original.id.clone(), deleted_at: 20 }],
            tasks: vec![],
        };
        assert!(target.import_sync_payload(&payload).is_err());
        assert_eq!(target.list_memories().unwrap(), vec![original]);
        assert!(target.list_memory_tombstones().unwrap().is_empty());
    }

    #[test]
    fn failed_task_journal_rolls_back_task_and_preceding_memory() {
        let source = AgentStore::open_in_memory().unwrap();
        source.create_or_update_memory("fact", "synthetic fact", "user", "", "topic", 10).unwrap();
        let task = source.create_task("synthetic task", 20).unwrap();
        let archive = export_payload(&source, "synthetic-source", 50).unwrap();
        let target = AgentStore::open_in_memory().unwrap();
        target.fail_sync_task_journal_for_test().unwrap();
        assert!(target.import_sync_payload(&archive).is_err());
        assert!(target.list_memories().unwrap().is_empty());
        assert!(target.get_task(&task.id).unwrap().is_none());
    }

    #[test]
    fn test_sync_tombstone_wins_over_clock_skewed_memory_update() {
        let store = AgentStore::open_in_memory().unwrap();
        let payload = SyncPayload {
            device_id: "source-device".to_string(),
            timestamp: 40,
            memories: vec![MemoryRecord {
                id: "deleted-memory".to_string(),
                kind: "fact".to_string(),
                content: "stale archive content".to_string(),
                source: "user".to_string(),
                source_reference: String::new(),
                created_at: 1,
                // This timestamp can be ahead of the deletion device's clock.
                updated_at: 30,
            }],
            tombstones: vec![TombstoneRecord {
                id: "deleted-memory".to_string(),
                deleted_at: 20,
            }],
            tasks: Vec::new(),
        };

        let stats = store.import_sync_payload(&payload).unwrap();

        assert_eq!(stats.applied_tombstones, 1);
        assert_eq!(stats.skipped_records, 1);
        assert!(store.list_memories().unwrap().is_empty());
        assert_eq!(store.list_memory_tombstones().unwrap(), vec![("deleted-memory".to_string(), 20)]);
    }

    #[test]
    fn two_offline_replicas_propagate_deletion_and_reject_old_archive_replay() {
        let left = AgentStore::open_in_memory().unwrap();
        let right = AgentStore::open_in_memory().unwrap();
        let original = left.create_or_update_memory("fact", "synthetic original", "user", "", "topic", 10).unwrap();
        let old_archive = export_payload(&left, "left", 50).unwrap();
        right.import_sync_payload(&old_archive).unwrap();

        let mut offline_edit = original.clone();
        offline_edit.content = "synthetic offline edit".to_string();
        offline_edit.updated_at = 100;
        right.upsert_synced_memory(&offline_edit).unwrap();
        left.delete_memory(&original.id, 20).unwrap();
        let deletion = export_payload(&left, "left", 50).unwrap();
        assert_eq!(right.list_memories().unwrap()[0].content, "synthetic offline edit");
        right.import_sync_payload(&deletion).unwrap();
        assert!(right.list_memories().unwrap().is_empty());

        right.import_sync_payload(&old_archive).unwrap();
        let returned = export_payload(&right, "right", 50).unwrap();
        left.import_sync_payload(&returned).unwrap();
        left.import_sync_payload(&old_archive).unwrap();
        assert!(left.list_memories().unwrap().is_empty());
        assert!(right.list_memories().unwrap().is_empty());
        assert_eq!(left.list_memory_tombstones().unwrap(), right.list_memory_tombstones().unwrap());
    }

    #[test]
    fn test_cross_device_task_state_migration() {
        use crate::plan::{ExecutionPlan, Step};
        use crate::task::TaskStatus;

        let temp1 = std::env::temp_dir().join(format!("store_dev1_{}", now_millis()));
        let temp2 = std::env::temp_dir().join(format!("store_dev2_{}", now_millis()));
        let store1 = AgentStore::open(temp1.to_str().unwrap()).unwrap();
        let store2 = AgentStore::open(temp2.to_str().unwrap()).unwrap();

        let now = 10_000;

        // 1. Device 1 (phone) creates task "撰写周报"
        let task = store1.create_task("撰写周报", now).unwrap();
        let plan = ExecutionPlan::new(
            &task.id,
            "撰写本周研发进展报告",
            vec![
                Step {
                    index: 0,
                    title: "收集代码提交记录".to_string(),
                    capability: "demo.note.read".to_string(),
                    scope: "synthetic.welcome".to_string(),
                    prompt: "".to_string(),
                    status: "done".to_string(),
                    observation: "已提取本周 12 次提交".to_string(),
                    executed_at: now + 10,
                },
                Step {
                    index: 1,
                    title: "格式化 Markdown 摘要".to_string(),
                    capability: "demo.status.read".to_string(),
                    scope: "synthetic.device_status".to_string(),
                    prompt: "".to_string(),
                    status: "pending".to_string(),
                    observation: "".to_string(),
                    executed_at: 0,
                },
            ],
        );
        store1.save_plan(&task.id, &plan, now + 10).unwrap();
        store1.save_step_checkpoint(&task.id, 0, "已提取本周 12 次提交", now + 10).unwrap();
        store1.transition_task(&task.id, TaskStatus::Paused, now + 20).unwrap();

        // 2. Export from Device 1 (phone)
        let sync_pkg = export_payload(&store1, "pixel6a-device", 50).unwrap();

        // 3. Import into Device 2 (desktop)
        let stats = store2.import_sync_payload(&sync_pkg).unwrap();
        assert_eq!(stats.imported_tasks, 1);

        // 4. Verify task state on Device 2
        let dev2_task = store2.get_task(&task.id).unwrap().expect("Task must exist on dev2");
        assert_eq!(dev2_task.title, "撰写周报");
        assert_eq!(dev2_task.status, TaskStatus::Paused);
        assert_eq!(dev2_task.execution_step, 1);
        assert_eq!(dev2_task.plan.as_ref().unwrap().steps[0].status, "done");

        // 5. Device 2 continues execution: execute step 1 and complete task
        store2.transition_task(&task.id, TaskStatus::Active, now + 100).unwrap();
        store2.save_step_checkpoint(&task.id, 1, "Markdown 报告已生成", now + 110).unwrap();
        store2.complete_task(&task.id, "周报撰写完成并已归档", now + 120).unwrap();

        let completed_task = store2.get_task(&task.id).unwrap().unwrap();
        assert_eq!(completed_task.status, TaskStatus::Completed);
        assert_eq!(completed_task.result, "周报撰写完成并已归档");

        // 6. Sync back to Device 1
        let dev2_sync_pkg = export_payload(&store2, "desktop-device", 50).unwrap();
        let stats_back = store1.import_sync_payload(&dev2_sync_pkg).unwrap();
        assert_eq!(stats_back.imported_tasks, 1); // updated via LWW

        let synced_back = store1.get_task(&task.id).unwrap().unwrap();
        assert_eq!(synced_back.status, TaskStatus::Completed);
        assert_eq!(synced_back.result, "周报撰写完成并已归档");

        let _ = std::fs::remove_dir_all(&temp1);
        let _ = std::fs::remove_dir_all(&temp2);
    }
}
