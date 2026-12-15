import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AdminTaskTableRow } from "@/components/admin/admin-tasks-page/AdminTaskTable";
import { taskIsCancelable } from "@/lib/tasks";
import { createTask } from "@/test/fixtures";
import type { TaskInfo } from "@/types/api";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (key: string) => key,
	}),
}));

function renderRow(task: TaskInfo) {
	const onCancel = vi.fn();
	const onRetry = vi.fn();
	render(
		<table>
			<tbody>
				<AdminTaskTableRow
					formatTaskSource={() => "source"}
					onCancel={onCancel}
					onOpenDetail={vi.fn()}
					onRetry={onRetry}
					pendingTaskId={null}
					task={task}
				/>
			</tbody>
		</table>,
	);
	return { onCancel, onRetry };
}

describe("taskIsCancelable", () => {
	it("allows cancelling queued and running tasks only", () => {
		const cancelable = (["pending", "processing", "retry"] as const).map(
			(status) => taskIsCancelable({ status }),
		);
		const finished = (
			["canceling", "succeeded", "failed", "canceled"] as const
		).map((status) => taskIsCancelable({ status }));

		expect(cancelable).toEqual([true, true, true]);
		expect(finished).toEqual([false, false, false, false]);
	});
});

describe("AdminTaskTableRow actions", () => {
	it("offers cancel for a queued task", () => {
		const { onCancel, onRetry } = renderRow(
			createTask({ id: 7, status: "pending", can_retry: false }),
		);

		fireEvent.click(screen.getByRole("button", { name: /admin.tasks.cancel/ }));

		expect(onCancel).toHaveBeenCalledWith(7);
		expect(onRetry).not.toHaveBeenCalled();
		expect(
			screen.queryByRole("button", { name: /admin.tasks.retry/ }),
		).toBeNull();
	});

	it("offers retry for a waiting task an operator may readmit", () => {
		const { onRetry } = renderRow(
			createTask({ id: 8, status: "retry", can_retry: true }),
		);

		fireEvent.click(screen.getByRole("button", { name: /admin.tasks.retry/ }));

		expect(onRetry).toHaveBeenCalledWith(8);
	});

	it("disables retry for a failure that allows none", () => {
		renderRow(createTask({ id: 9, status: "failed", can_retry: false }));

		expect(
			screen.getByRole("button", { name: /admin.tasks.retry/ }),
		).toBeDisabled();
	});
});
