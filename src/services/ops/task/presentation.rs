//! Stable API presentation metadata for background tasks.

use std::collections::BTreeMap;

use serde_json::Value;

use super::types::{
    BackgroundTaskStatus, TaskPayload, TaskPresentation, TaskPresentationCode,
    TaskPresentationMessage,
};

pub(super) fn build_task_presentation(
    payload: &TaskPayload,
    status: BackgroundTaskStatus,
    last_error: Option<&str>,
) -> TaskPresentation {
    TaskPresentation {
        title: Some(title_message(payload)),
        status: status_message(status, last_error),
    }
}

fn title_message(payload: &TaskPayload) -> TaskPresentationMessage {
    match payload {
        TaskPayload::TexturePreviewGenerate(payload) => message(
            TaskPresentationCode::TexturePreviewGenerateHash,
            BTreeMap::from([(
                "texture_hash".to_string(),
                Value::String(payload.texture_hash.clone()),
            )]),
        ),
        TaskPayload::AccountPurge(payload) => message(
            TaskPresentationCode::AccountPurge,
            BTreeMap::from([("account_id".to_string(), Value::from(payload.account_id))]),
        ),
    }
}

fn status_message(
    status: BackgroundTaskStatus,
    last_error: Option<&str>,
) -> Option<TaskPresentationMessage> {
    match status {
        BackgroundTaskStatus::Succeeded => Some(message(
            TaskPresentationCode::StatusTextSucceeded,
            BTreeMap::new(),
        )),
        BackgroundTaskStatus::Failed => {
            let mut params = BTreeMap::new();
            if let Some(error) = last_error.filter(|error| !error.is_empty()) {
                params.insert("error".to_string(), Value::String(error.to_string()));
            }
            Some(message(TaskPresentationCode::StatusTextFailed, params))
        }
        BackgroundTaskStatus::Canceled => Some(message(
            TaskPresentationCode::StatusTextQuiet,
            BTreeMap::new(),
        )),
        BackgroundTaskStatus::Pending
        | BackgroundTaskStatus::Processing
        | BackgroundTaskStatus::Canceling
        | BackgroundTaskStatus::Retry => None,
    }
}

fn message(code: TaskPresentationCode, params: BTreeMap<String, Value>) -> TaskPresentationMessage {
    TaskPresentationMessage { code, params }
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::*;
    use crate::services::ops::task::types::{
        AccountPurgeTaskPayload, TexturePreviewGenerateTaskPayload,
    };

    fn payload() -> TaskPayload {
        TaskPayload::TexturePreviewGenerate(TexturePreviewGenerateTaskPayload {
            texture_hash: "a".repeat(64),
            texture_model: aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel::Slim,
        })
    }

    #[test]
    fn texture_preview_task_gets_stable_title_code_with_hash_param() {
        let presentation = build_task_presentation(&payload(), BackgroundTaskStatus::Pending, None);

        let title = presentation.title.expect("title should be present");
        assert_eq!(title.code, TaskPresentationCode::TexturePreviewGenerateHash);
        assert_eq!(
            title.params.get("texture_hash").and_then(|v| v.as_str()),
            Some("a".repeat(64).as_str())
        );
        assert!(presentation.status.is_none());
    }

    #[test]
    fn account_purge_task_gets_stable_title_code_with_account_param() {
        let presentation = build_task_presentation(
            &TaskPayload::AccountPurge(AccountPurgeTaskPayload { account_id: 3 }),
            BackgroundTaskStatus::Succeeded,
            None,
        );

        let title = presentation.title.expect("title should be present");
        assert_eq!(title.code, TaskPresentationCode::AccountPurge);
        assert_eq!(
            title.params.get("account_id").and_then(|v| v.as_i64()),
            Some(3)
        );
        let status = presentation
            .status
            .expect("a finished purge has a status line");
        assert_eq!(status.code, TaskPresentationCode::StatusTextSucceeded);
    }

    #[test]
    fn finished_statuses_get_status_lines() {
        let failed = build_task_presentation(
            &payload(),
            BackgroundTaskStatus::Failed,
            Some("render failed"),
        )
        .status
        .expect("a failed task has a status line");
        assert_eq!(failed.code, TaskPresentationCode::StatusTextFailed);
        assert_eq!(failed.params["error"], "render failed");

        for (status, code) in [
            (
                BackgroundTaskStatus::Succeeded,
                TaskPresentationCode::StatusTextSucceeded,
            ),
            (
                BackgroundTaskStatus::Canceled,
                TaskPresentationCode::StatusTextQuiet,
            ),
        ] {
            let line = build_task_presentation(&payload(), status, None).status;
            assert_eq!(line.map(|line| line.code), Some(code), "{status:?}");
        }
        assert!(
            build_task_presentation(&payload(), BackgroundTaskStatus::Canceling, None)
                .status
                .is_none()
        );
    }
}
