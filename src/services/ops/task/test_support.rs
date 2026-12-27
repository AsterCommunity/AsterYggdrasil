//! Helpers of the tests that read or run the product's task queue.

use aster_forge_api::PageLimit;
use aster_forge_tasks::{TaskEntry, TaskFilter, TaskView};

use crate::runtime::AppState;

/// Every task of the product's queue, newest first.
pub(crate) async fn tasks(state: &AppState) -> Vec<TaskView> {
    state
        .task_queue()
        .list(&TaskFilter::default(), PageLimit::new(1_000, 1_000), None)
        .await
        .expect("the task list should read")
        .items
        .into_iter()
        .map(|entry| match entry {
            TaskEntry::Task(task) => task,
            TaskEntry::Undecodable(id) => panic!("task {id} does not decode"),
        })
        .collect()
}

/// Runs every due task to its end, as the consumers would, and returns how many dispatches
/// claimed a task.
pub(crate) async fn run_due(state: &AppState) -> usize {
    crate::runtime::tasks::task_consumers(state)
        .run_due()
        .await
        .expect("the due tasks should run")
        .claimed
}

/// The builtin Steve skin's hash: a preview of it renders without an upload.
pub(crate) const STEVE_HASH: &str =
    "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";

/// A hash that resolves to nothing: its preview fails for good (a record-not-found render never
/// retries), which is how the admin tests obtain a terminally failed task.
pub(crate) const MISSING_TEXTURE_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[test]
fn steve_is_a_builtin_default_skin() {
    let skin = crate::services::texture::embedded_default_skin_by_hash(STEVE_HASH)
        .expect("Steve is builtin");
    assert_eq!(
        skin.model,
        aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel::Default
    );
}
