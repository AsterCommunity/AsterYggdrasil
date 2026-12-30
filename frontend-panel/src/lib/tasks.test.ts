import { describe, expect, it, vi } from "vitest";
import { createTask } from "@/test/fixtures";
import type { TaskStepInfo } from "@/types/api";
import {
	formatTaskDetail,
	formatTaskKind,
	formatTaskStatusLabel,
	formatTaskStepStatus,
	formatTaskStepTitle,
	formatTaskTitle,
	stepCircleClass,
	stepCircleLabel,
	stepProgressPercent,
	taskExecutionAt,
	taskHasExpandableDetails,
	taskIsCancelable,
	taskStatusBadgeClass,
} from "./tasks";

function translator(overrides: Record<string, string> = {}) {
	return vi.fn((key: string, values?: Record<string, unknown>) => {
		if (key in overrides) return overrides[key] as string;
		if (key === "admin.tasks.withParams")
			return `${key}:${JSON.stringify(values)}`;
		return key;
	});
}

const step: TaskStepInfo = {
	key: "scan",
	progress_current: 1,
	progress_total: 2,
	status: "active",
	title: "Scan files",
};

describe("task presentation helpers", () => {
	it("formats titles from presentation messages with fallback rules", () => {
		const t = translator();
		expect(
			formatTaskTitle(t, {
				display_name: "Fallback title",
				presentation: null,
			}),
		).toBe("Fallback title");
		expect(
			formatTaskTitle(t, {
				display_name: "Fallback title",
				presentation: { title: null },
			}),
		).toBe("Fallback title");
		expect(
			formatTaskTitle(t, {
				display_name: "Fallback title",
				presentation: {
					title: { code: "account_purge", params: { count: 2, name: "A" } },
				},
			}),
		).toBe("Fallback title");
		expect(
			formatTaskTitle(
				translator({
					"admin.tasks.presentation.texture_preview_generate_hash":
						"Preview {hash}",
				}),
				{
					display_name: "Fallback",
					presentation: {
						title: {
							code: "texture_preview_generate_hash",
							params: { hash: "abc" },
						},
					},
				},
			),
		).toBe("Preview {hash}");
		expect(
			formatTaskTitle(t, {
				display_name: "Fallback title",
				presentation: {
					title: {
						code: "texture_preview_generate_hash",
						params: { nested: { ignored: true } },
					},
				},
			}),
		).toBe("Fallback title");
	});

	it("formats task details in error, presentation, status text order", () => {
		const t = translator();
		expect(
			formatTaskDetail(t, {
				last_error: "  boom  ",
				presentation: { status: { code: "status_text_failed" } },
				status_text: "ignored",
			}),
		).toBe("boom");
		expect(
			formatTaskDetail(
				translator({
					"admin.tasks.presentation.status_text_succeeded": "Ready",
				}),
				{
					last_error: null,
					presentation: { status: { code: "status_text_succeeded" } },
					status_text: "ignored",
				},
			),
		).toBe("Ready");
		expect(
			formatTaskDetail(t, {
				last_error: null,
				presentation: null,
				status_text: "  status text  ",
			}),
		).toBe("status text");
		expect(
			formatTaskDetail(t, {
				last_error: null,
				presentation: null,
				status_text: null,
			}),
		).toBe("-");
		expect(
			formatTaskDetail(
				t,
				{ last_error: "   ", presentation: null, status_text: null },
				"empty",
			),
		).toBe("empty");
	});

	it("falls back to humanized labels when translations are missing", () => {
		const t = translator({
			"admin.tasks.status.pending": "Waiting",
			"admin.tasks.kind.account_purge": "Purge",
			"admin.tasks.stepStatus.active": "Running",
			"admin.tasks.steps.texture_preview_generate.scan": "Scan translated",
		});
		expect(formatTaskStatusLabel(t, "pending")).toBe("Waiting");
		expect(formatTaskStatusLabel(t, "succeeded")).toBe("Succeeded");
		expect(formatTaskKind(t, "account_purge")).toBe("Purge");
		expect(formatTaskKind(t, "texture_preview_generate")).toBe(
			"Texture preview generate",
		);
		expect(formatTaskStepStatus(t, "active")).toBe("Running");
		expect(formatTaskStepStatus(t, "skipped")).toBe("Skipped");
		expect(formatTaskStepTitle(t, "texture_preview_generate", step)).toBe(
			"Scan translated",
		);
		expect(
			formatTaskStepTitle(translator(), "texture_preview_generate", step),
		).toBe("Scan files");
	});

	it("derives execution and detail flags from task fields", () => {
		const base = createTask({ created_at: "created", started_at: null });
		expect(taskExecutionAt(base)).toBe("created");
		expect(taskExecutionAt({ ...base, started_at: "started" })).toBe("started");
		expect(taskHasExpandableDetails(base)).toBe(false);
		expect(taskHasExpandableDetails({ ...base, steps: [step] })).toBe(true);
		expect(taskHasExpandableDetails({ ...base, last_error: "boom" })).toBe(
			true,
		);
		expect(taskHasExpandableDetails({ ...base, status_text: "status" })).toBe(
			true,
		);
		expect(
			taskHasExpandableDetails({
				...base,
				result: { kind: "account_purge", purged_users: 1 } as never,
			}),
		).toBe(true);
		expect(taskHasExpandableDetails({ ...base, presentation: {} })).toBe(true);
		expect(taskHasExpandableDetails({ ...base, last_error: "  " })).toBe(false);
	});

	it("maps statuses to badge and step classes", () => {
		expect(taskStatusBadgeClass("succeeded")).toContain("success");
		expect(taskStatusBadgeClass("failed")).toContain("destructive");
		expect(taskStatusBadgeClass("processing")).toContain("warning");
		expect(taskStatusBadgeClass("canceling")).toContain("warning");
		expect(taskStatusBadgeClass("retry")).toContain("warning");
		expect(taskStatusBadgeClass("pending")).toContain("primary-soft");
		expect(taskStatusBadgeClass("canceled")).toContain("muted");
		for (const status of ["pending", "processing", "retry"] as const) {
			expect(taskIsCancelable({ status })).toBe(true);
		}
		for (const status of [
			"canceling",
			"succeeded",
			"failed",
			"canceled",
		] as const) {
			expect(taskIsCancelable({ status })).toBe(false);
		}
		expect(stepCircleClass("active")).toContain("ring-primary");
		expect(stepCircleClass("succeeded")).toContain("bg-primary");
		expect(stepCircleClass("failed")).toContain("destructive");
		expect(stepCircleClass("skipped")).toContain("muted");
		expect(stepCircleClass("canceled")).toContain("muted");
		expect(stepCircleClass("pending")).toContain("background");
		expect(stepCircleLabel(0, "active")).toBe("1");
		expect(stepCircleLabel(1, "failed")).toBe("!");
		expect(stepCircleLabel(2, "canceled")).toBe("X");
	});

	it("calculates clamped step progress percentages", () => {
		expect(
			stepProgressPercent({
				...step,
				progress_current: 0,
				progress_total: 0,
				status: "succeeded",
			}),
		).toBe(100);
		expect(
			stepProgressPercent({
				...step,
				progress_current: 0,
				progress_total: 0,
				status: "active",
			}),
		).toBe(0);
		expect(
			stepProgressPercent({
				...step,
				progress_current: 1,
				progress_total: 3,
			}),
		).toBe(33);
		expect(
			stepProgressPercent({
				...step,
				progress_current: 9,
				progress_total: 3,
			}),
		).toBe(100);
		expect(
			stepProgressPercent({
				...step,
				progress_current: -2,
				progress_total: 3,
			}),
		).toBe(0);
	});
});
