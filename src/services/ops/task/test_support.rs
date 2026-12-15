//! Helpers of the tests that read or run the product's task queue.

use aster_forge_tasks::{TaskEntry, TaskFilter, TaskView};

use crate::runtime::AppState;

/// Every task of the product's queue, newest first.
pub(crate) async fn tasks(state: &AppState) -> Vec<TaskView> {
    state
        .task_queue()
        .list(&TaskFilter::default(), 1_000, None)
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

/// Runs every due task to its end, as the consumers would, and returns how many attempts ran.
pub(crate) async fn run_due(state: &AppState) -> usize {
    crate::runtime::tasks::task_consumers(state)
        .run_due()
        .await
        .expect("the due tasks should run")
}
