import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
	AdminTaskDetailDialog,
	AdminTaskTableRow,
	AdminUndecodableTaskRow,
} from "@/components/admin/admin-tasks-page/AdminTaskTable";
import { createTask } from "@/test/fixtures";
import type { TaskInfo, TaskStepInfo } from "@/types/api";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (key: string, values?: Record<string, unknown>) =>
			values && Object.keys(values).length > 0
				? `${key}:${JSON.stringify(values)}`
				: key,
	}),
}));

function task(overrides: Partial<TaskInfo> = {}): TaskInfo {
	return createTask({ id: 7, ...overrides });
}

function renderRow(
	taskInfo: TaskInfo,
	{
		onCancel = vi.fn(),
		onOpenDetail = vi.fn(),
		onRetry = vi.fn(),
		pendingTaskId = null,
	}: {
		onCancel?: (taskId: number) => void;
		onOpenDetail?: (taskId: number) => void;
		onRetry?: (taskId: number) => void;
		pendingTaskId?: number | null;
	} = {},
) {
	render(
		<table>
			<tbody>
				<AdminTaskTableRow
					formatTaskSource={(item) => `source-${item.id}`}
					onCancel={onCancel}
					onOpenDetail={onOpenDetail}
					onRetry={onRetry}
					pendingTaskId={pendingTaskId}
					task={taskInfo}
				/>
			</tbody>
		</table>,
	);
	return { onCancel, onOpenDetail, onRetry };
}

function renderDetail(
	taskInfo: TaskInfo | null,
	{
		onCancel = vi.fn(),
		onOpenDetailChange = vi.fn(),
		onRetry = vi.fn(),
		pendingTaskId = null,
	}: {
		onCancel?: (taskId: number) => void;
		onOpenDetailChange?: (open: boolean) => void;
		onRetry?: (taskId: number) => void;
		pendingTaskId?: number | null;
	} = {},
) {
	render(
		<AdminTaskDetailDialog
			detailTask={taskInfo}
			formatTaskSource={(item) => `source-${item.id}`}
			onCancel={onCancel}
			onOpenDetailChange={onOpenDetailChange}
			onRetry={onRetry}
			pendingTaskId={pendingTaskId}
		/>,
	);
	return { onCancel, onOpenDetailChange, onRetry };
}

const steps: TaskStepInfo[] = [
	{
		detail: "Downloaded texture bytes",
		finished_at: "2026-06-15T08:02:00.000Z",
		key: "download",
		progress_current: 2,
		progress_total: 4,
		started_at: "2026-06-15T08:01:00.000Z",
		status: "succeeded",
		title: "Download",
	},
	{
		detail: null,
		finished_at: null,
		key: "render",
		progress_current: 0,
		progress_total: 0,
		started_at: null,
		status: "failed",
		title: "Render",
	},
	{
		detail: null,
		finished_at: null,
		key: "cleanup",
		progress_current: 1,
		progress_total: 0,
		started_at: "2026-06-15T08:03:00.000Z",
		status: "pending",
		title: "Cleanup",
	},
];

describe("AdminTaskTableRow boundary behavior", () => {
	it("shows bounded progress with totals and clamps percentages", () => {
		renderRow(
			task({
				progress_current: 1,
				progress_percent: 140,
				progress_total: 4,
				status_text: "Working",
			}),
		);

		expect(screen.getByText("140% · 1/4")).toBeInTheDocument();
		const bar = screen.getByText("140% · 1/4").previousElementSibling
			?.firstElementChild as HTMLElement;
		expect(bar).toHaveStyle({ width: "100%" });

		renderRow(task({ progress_percent: -5, progress_total: 0 }));
		expect(screen.getByText("-5%")).toBeInTheDocument();
	});

	it("opens the detail dialog from clicks and keyboard only when expandable", () => {
		const { onOpenDetail } = renderRow(
			task({ id: 11, status_text: "Waiting for worker" }),
		);

		const row = screen.getByText("Texture preview").closest("tr");
		if (!row) throw new Error("Expected task row");
		expect(row).toHaveAttribute("role", "button");
		expect(row).toHaveAttribute("tabindex", "0");
		fireEvent.click(row);
		expect(onOpenDetail).toHaveBeenCalledWith(11);

		fireEvent.keyDown(row, { key: "Enter" });
		fireEvent.keyDown(row, { key: " " });
		fireEvent.keyDown(row, { key: "a" });
		expect(onOpenDetail).toHaveBeenCalledTimes(3);
	});

	it("ignores clicks and keys on rows without expandable details", () => {
		const { onOpenDetail } = renderRow(task({ id: 12 }));

		const row = screen.getByRole("row");
		expect(row).not.toHaveAttribute("role", "button");
		fireEvent.click(row);
		fireEvent.keyDown(row, { key: "Enter" });
		fireEvent.keyDown(row, { key: " " });
		expect(onOpenDetail).not.toHaveBeenCalled();
	});

	it("shows pending spinners and disables the active row action", () => {
		const { onCancel, onOpenDetail } = renderRow(
			task({
				id: 13,
				can_retry: false,
				status: "pending",
				status_text: "Queued",
			}),
			{ pendingTaskId: 13 },
		);

		const cancel = screen.getByRole("button", {
			exact: true,
			name: "admin.tasks.cancel",
		});
		expect(cancel).toBeDisabled();
		fireEvent.click(cancel);
		expect(onCancel).not.toHaveBeenCalled();
		expect(onOpenDetail).not.toHaveBeenCalled();
	});

	it("does not open the row detail from disabled or keyboard-activated row actions", () => {
		const { onOpenDetail } = renderRow(
			task({
				id: 15,
				can_retry: false,
				status: "failed",
				status_text: "Failed",
			}),
		);

		const retry = screen.getByRole("button", {
			exact: true,
			name: "admin.tasks.retry",
		});
		expect(retry).toBeDisabled();
		fireEvent.click(retry);
		fireEvent.keyDown(retry, { key: "Enter" });
		fireEvent.keyDown(retry, { key: " " });
		expect(onOpenDetail).not.toHaveBeenCalled();

		fireEvent.click(screen.getByText("source-15"));
		expect(onOpenDetail).toHaveBeenCalledWith(15);
	});

	it("retries without opening the row detail", () => {
		const { onOpenDetail, onRetry } = renderRow(
			task({
				id: 14,
				can_retry: true,
				status: "failed",
				status_text: "Failed",
			}),
		);

		const retry = screen.getByRole("button", {
			exact: true,
			name: "admin.tasks.retry",
		});
		fireEvent.click(retry);
		expect(onRetry).toHaveBeenCalledWith(14);
		expect(onOpenDetail).not.toHaveBeenCalled();
	});

	it("renders undecodable task rows across all columns", () => {
		render(
			<table>
				<tbody>
					<AdminUndecodableTaskRow id={99} />
				</tbody>
			</table>,
		);

		expect(
			screen.getByText('admin.tasks.undecodable:{"id":99}'),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.tasks.undecodableDetail"),
		).toBeInTheDocument();
	});
});

describe("AdminTaskDetailDialog boundary behavior", () => {
	it("renders metadata, optional timestamps, and every step variant", async () => {
		renderDetail(
			task({
				attempt_count: 2,
				created_at: "2026-06-15T08:00:00.000Z",
				display_name: "Long running render",
				finished_at: null,
				id: 21,
				max_attempts: 5,
				progress_current: 1,
				progress_percent: 25,
				progress_total: 4,
				started_at: null,
				status: "processing",
				status_text: "Working",
				steps,
				updated_at: "2026-06-15T08:05:00.000Z",
			}),
		);

		const dialog = await screen.findByRole("dialog");
		expect(dialog).toHaveTextContent("Long running render");
		expect(dialog).toHaveTextContent("#21");
		expect(dialog).toHaveTextContent("2/5");
		expect(dialog).toHaveTextContent("source-21");
		expect(dialog).toHaveTextContent("Working");
		expect(screen.getByText("Download")).toBeInTheDocument();
		expect(screen.getByText("Render")).toBeInTheDocument();
		expect(screen.getByText("Cleanup")).toBeInTheDocument();
		expect(screen.getByText("Downloaded texture bytes")).toBeInTheDocument();
		expect(screen.getByText("50%")).toBeInTheDocument();
		expect(screen.getByText("!")).toBeInTheDocument();
		expect(screen.getAllByText(/admin\.tasks\.detail\.startedAt/)).toHaveLength(
			2,
		);
		expect(
			screen.getAllByText(/admin\.tasks\.detail\.finishedAt/),
		).toHaveLength(1);
	});

	it("offers a cancel action in the footer and disables it while pending", async () => {
		const { onCancel, onRetry } = renderDetail(
			task({
				can_retry: false,
				id: 22,
				status: "pending",
				status_text: "Queued",
				steps: [],
			}),
			{ pendingTaskId: 22 },
		);

		await screen.findByRole("dialog");
		const cancel = screen.getByRole("button", {
			exact: true,
			name: "admin.tasks.cancel",
		});
		expect(cancel).toBeDisabled();
		fireEvent.click(cancel);
		expect(onCancel).not.toHaveBeenCalled();
		expect(onRetry).not.toHaveBeenCalled();
		expect(
			screen.queryByText("admin.tasks.detail.steps"),
		).not.toBeInTheDocument();
	});

	it("offers retry in the footer for a retryable task", async () => {
		const { onRetry } = renderDetail(
			task({
				can_retry: true,
				id: 23,
				status: "failed",
				status_text: "Failed",
			}),
		);

		await screen.findByRole("dialog");
		fireEvent.click(
			screen.getByRole("button", {
				exact: true,
				name: "admin.tasks.retry",
			}),
		);
		expect(onRetry).toHaveBeenCalledWith(23);
	});

	it("omits the footer when the task has no actions and renders nothing when closed", async () => {
		renderDetail(
			task({
				can_retry: false,
				id: 24,
				status: "succeeded",
				status_text: "Done",
			}),
		);

		await screen.findByRole("dialog");
		expect(
			screen.queryByRole("button", {
				exact: true,
				name: "admin.tasks.cancel",
			}),
		).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", {
				exact: true,
				name: "admin.tasks.retry",
			}),
		).not.toBeInTheDocument();
	});

	it("does not render dialog content when no detail task is selected", async () => {
		renderDetail(null);

		await waitFor(() =>
			expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
		);
	});
});
