import { describe, expect, it } from "vitest";
import enTasks from "@/i18n/locales/en-US/admin-tasks.json";
import zhTasks from "@/i18n/locales/zh-CN/admin-tasks.json";
import type { BackgroundTaskKind, TaskPresentationCode } from "@/types/api";

// `satisfies Record<Union, true>` makes these lists exhaustive at type level:
// regenerating the OpenAPI bindings with a new backend code fails typecheck
// until the code is listed here, and the assertions below then require a
// translation in both locales instead of silently falling back to the
// backend display name.
const PRESENTATION_CODES = Object.keys({
	runtime_system_health_issue_detail: true,
	runtime_task_audit_cleanup: true,
	runtime_task_auth_session_cleanup: true,
	runtime_task_background_task_dispatch: true,
	runtime_task_contact_verification_token_cleanup: true,
	runtime_task_unactivated_account_cleanup: true,
	runtime_task_external_auth_flow_cleanup: true,
	runtime_task_mail_outbox_dispatch: true,
	runtime_task_system_health_check: true,
	runtime_task_task_cleanup: true,
	runtime_task_yggdrasil_storage_consistency_check: true,
	runtime_task_yggdrasil_texture_cleanup: true,
	runtime_task_yggdrasil_token_cleanup: true,
	status_text_failed: true,
	status_text_quiet: true,
	status_text_succeeded: true,
	status_text_system_healthy: true,
	texture_preview_generate_hash: true,
	account_purge_account: true,
} satisfies Record<TaskPresentationCode, true>);

const TASK_KINDS = Object.keys({
	system_runtime: true,
	texture_preview_generate: true,
	account_purge: true,
} satisfies Record<BackgroundTaskKind, true>);

const locales = [
	["en-US", enTasks.admin.tasks],
	["zh-CN", zhTasks.admin.tasks],
] as const;

describe("admin task copy", () => {
	it.each(locales)(
		"translates every task presentation code in %s",
		(_, tasks) => {
			const presentation: Record<string, string> = tasks.presentation;
			expect(
				PRESENTATION_CODES.filter((code) => !presentation[code]?.trim()),
			).toEqual([]);
		},
	);

	it.each(locales)(
		"translates every background task kind in %s",
		(_, tasks) => {
			const kinds: Record<string, string> = tasks.kind;
			expect(TASK_KINDS.filter((kind) => !kinds[kind]?.trim())).toEqual([]);
		},
	);
});
