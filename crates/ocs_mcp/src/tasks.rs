//! MCP task records (the modern protocol's task extension) and their
//! in-memory store. Tasks are scoped to the MCP client that created them
//! and expire after [`TASK_TTL_MS`].
//!
//! `protocol::poll_task` polls single-op execute tasks directly by
//! request id (`task_operation_request`); batch/capture/read tasks still
//! re-issue the retained call with a zero wait. When the bridge gains a
//! completion-progress report (see the `bridge` module's transport trait),
//! this store is where completion lands instead; the store itself does not
//! need to change.

use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub(crate) const TASK_TTL_MS: u64 = 3_600_000;
pub(crate) struct McpTask {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) arguments: Value,
    pub(crate) created_at: String,
    pub(crate) last_updated_at: String,
    pub(crate) result: Option<Value>,
    pub(crate) error: Option<Value>,
    /// Cooperative cancel acknowledged: polls report `cancelled` and late
    /// completions are discarded (checked before result/error).
    pub(crate) cancelled: bool,
    /// The client's `_meta.progressToken` from the creating call, when it
    /// sent one: polls that still find the task working emit a
    /// `notifications/progress` carrying it.
    pub(crate) progress_token: Option<Value>,
    /// How many polls have found this task still working (the progress
    /// counter reported alongside `progress_token`).
    pub(crate) polls: u64,
}

pub(crate) struct StoredTask {
    pub(crate) expires_at: Instant,
    /// The MCP client that created it; another client never sees it.
    pub(crate) client: String,
    pub(crate) task: McpTask,
}

#[derive(Default)]
pub(crate) struct TaskStore {
    pub(crate) tasks: VecDeque<StoredTask>,
}

impl TaskStore {
    /// A task of the stdio client (tests and the single-client transport).
    #[cfg(test)]
    pub(crate) fn insert(&mut self, task: McpTask) {
        self.insert_for("stdio", task);
    }

    pub(crate) fn insert_for(&mut self, client: &str, task: McpTask) {
        self.insert_at_for(client, task, Instant::now());
    }

    #[cfg(test)]
    pub(crate) fn insert_at(&mut self, task: McpTask, now: Instant) {
        self.insert_at_for("stdio", task, now);
    }

    pub(crate) fn insert_at_for(&mut self, client: &str, task: McpTask, now: Instant) {
        self.evict_expired_at(now);
        self.tasks.push_back(StoredTask {
            expires_at: now + Duration::from_millis(TASK_TTL_MS),
            client: client.to_string(),
            task,
        });
    }

    #[cfg(test)]
    pub(crate) fn get_mut(&mut self, id: &str) -> Option<&mut McpTask> {
        self.get_mut_at(id, Instant::now())
    }

    #[cfg(test)]
    pub(crate) fn get_mut_at(&mut self, id: &str, now: Instant) -> Option<&mut McpTask> {
        self.get_mut_at_for("stdio", id, now)
    }

    /// Drop every task of `client` (its HTTP session expired).
    pub(crate) fn remove_client(&mut self, client: &str) {
        self.tasks.retain(|stored| stored.client != client);
    }

    pub(crate) fn get_mut_for(&mut self, client: &str, id: &str) -> Option<&mut McpTask> {
        self.get_mut_at_for(client, id, Instant::now())
    }

    pub(crate) fn get_mut_at_for(&mut self, client: &str, id: &str, now: Instant) -> Option<&mut McpTask> {
        self.evict_expired_at(now);
        self.tasks
            .iter_mut()
            .find(|stored| stored.task.id == id && stored.client == client)
            .map(|stored| &mut stored.task)
    }

    pub(crate) fn evict_expired_at(&mut self, now: Instant) {
        self.tasks.retain(|stored| stored.expires_at > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::ResourceStore;
    use crate::util::iso8601_now;
    use serde_json::json;
    #[test]
    fn task_store_evicts_tasks_past_their_advertised_ttl() {
        let mk = |id: &str| McpTask {
            id: id.into(),
            name: "ocs_execute".into(),
            arguments: json!({}),
            created_at: iso8601_now(),
            last_updated_at: iso8601_now(),
            result: None,
            error: None,
            cancelled: false,
            progress_token: None,
            polls: 0,
        };
        let t0 = Instant::now();
        let mut store = TaskStore::default();
        store.insert_at(mk("first"), t0);

        let within_ttl = t0 + Duration::from_millis(TASK_TTL_MS) - Duration::from_secs(1);
        assert!(store.get_mut_at("first", within_ttl).is_some());

        let past_ttl = t0 + Duration::from_millis(TASK_TTL_MS) + Duration::from_secs(1);
        assert!(store.get_mut_at("first", past_ttl).is_none());

        store.insert_at(mk("first"), t0);
        store.insert_at(mk("second"), past_ttl);
        assert_eq!(store.tasks.len(), 1);
        assert!(store.get_mut_at("second", past_ttl).is_some());
    }

    #[test]
    fn tasks_batches_and_captures_stay_with_their_client() {
        let mut tasks = TaskStore::default();
        tasks.insert_for(
            "client-a",
            McpTask {
                id: "t-1".into(),
                name: "ocs_inspect".into(),
                arguments: json!({}),
                created_at: iso8601_now(),
                last_updated_at: iso8601_now(),
                result: None,
                error: None,
                cancelled: false,
                progress_token: None,
                polls: 0,
            },
        );
        assert!(tasks.get_mut_for("client-a", "t-1").is_some());
        assert!(tasks.get_mut_for("client-b", "t-1").is_none());

        let mut resources = ResourceStore::default();
        let uri = resources.for_client("client-a").insert(
            "s1",
            "aaaa111122223333",
            "AAAA".into(),
            3,
            json!({}),
        );
        assert!(resources.get_by_uri("client-a", &uri).is_some());
        assert!(resources.get_by_uri("client-b", &uri).is_none());
        assert!(resources
            .find_snapshot("client-a", "aaaa1111", Some("s1"))
            .is_ok());
        assert!(resources
            .find_snapshot("client-b", "aaaa1111", Some("s1"))
            .is_err());
    }
}
