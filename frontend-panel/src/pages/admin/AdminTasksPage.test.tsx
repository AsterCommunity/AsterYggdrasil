import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { createTask } from "@/test/fixtures";
import type { AdminTaskEntry } from "@/types/api";

const adminTaskServiceMock = vi.hoisted(() => ({
	cancel: vi.fn(),
	cleanup: vi.fn(),
	list: vi.fn(),
	retry: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/adminService", () => ({
	adminTaskService: adminTaskServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (key: string, values?: Record<string, unknown>) =>
			values ? `${key}:${JSON.stringify(values)}` : key,
	}),
}));

vi.mock("@/hooks/usePageTitle", () => ({ usePageTitle: vi.fn() }));

import AdminTasksPage from "./AdminTasksPage";

function taskEntry(
	overrides: Parameters<typeof createTask>[0] = {},
): AdminTaskEntry {
	return { ...createTask(overrides), entry: "task" } as AdminTaskEntry;
}

function taskPage(items: AdminTaskEntry[], total = items.length) {
	return {
		items,
		limit: 20,
		next_cursor: null,
		total,
	};
}

function firstButton(role: string, name: string | RegExp) {
	const button = screen.getAllByRole(role, { name })[0];
	if (!button) throw new Error(`Expected a ${role} matching ${String(name)}`);
	return button;
}

function clickFirstRefresh() {
	fireEvent.click(firstButton("button", "common.refresh"));
}

function renderPage(entry = "/app/admin/tasks") {
	return render(
		<MemoryRouter initialEntries={[entry]}>
			<AdminTasksPage />
		</MemoryRouter>,
	);
}

describe("AdminTasksPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminTaskServiceMock.list.mockResolvedValue(taskPage([]));
		adminTaskServiceMock.cancel.mockResolvedValue(undefined);
		adminTaskServiceMock.retry.mockResolvedValue(undefined);
		adminTaskServiceMock.cleanup.mockResolvedValue({ removed: 3 });
	});

	it("loads tasks and supports cancel, retry, and detail interactions", async () => {
		const cancelTask = taskEntry({
			id: 7,
			status: "pending",
			can_retry: false,
		});
		const retryTask = taskEntry({
			id: 8,
			status: "failed",
			can_retry: true,
			last_error: "boom",
		});
		adminTaskServiceMock.list.mockResolvedValue(
			taskPage([cancelTask, retryTask], 2),
		);
		renderPage();

		expect(await screen.findAllByText("Texture preview")).toHaveLength(2);
		expect(adminTaskServiceMock.list).toHaveBeenCalledWith(
			{ limit: 20 },
			expect.any(AbortSignal),
		);

		fireEvent.click(firstButton("button", /^admin\.tasks\.cancel$/));
		await waitFor(() =>
			expect(adminTaskServiceMock.cancel).toHaveBeenCalledWith(7),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.tasks.cancelRequested",
		);

		fireEvent.click(firstButton("button", /^admin\.tasks\.retry$/));
		await waitFor(() =>
			expect(adminTaskServiceMock.retry).toHaveBeenCalledWith(8),
		);
		expect(toastMock.success).toHaveBeenCalledWith("admin.tasks.retryQueued");

		const secondPreview = screen.getAllByText("Texture preview")[1];
		if (!secondPreview) throw new Error("Expected a second task preview");
		fireEvent.click(secondPreview);
		expect(
			await screen.findByText("admin.tasks.detail.currentState"),
		).toBeInTheDocument();
		expect(screen.getAllByText("boom").length).toBeGreaterThan(0);
	});

	it("applies status filters and renders undecodable task rows", async () => {
		adminTaskServiceMock.list.mockResolvedValue(
			taskPage([{ entry: "undecodable", id: 12 }]),
		);
		renderPage("/app/admin/tasks?status=failed");

		expect(
			await screen.findByText(/admin\.tasks\.undecodable:.*"id":12/),
		).toBeInTheDocument();
		expect(adminTaskServiceMock.list).toHaveBeenCalledWith(
			{ limit: 20, status: "failed" },
			expect.any(AbortSignal),
		);
	});

	it("opens the cleanup dialog, validates the date, and submits cleanup", async () => {
		renderPage();
		fireEvent.click(
			await screen.findByRole("button", {
				name: /admin\.tasks\.cleanup\.action/,
			}),
		);
		expect(
			await screen.findByRole("dialog", {
				name: "admin.tasks.cleanup.title",
			}),
		).toBeInTheDocument();
		const dateInput = screen.getByLabelText(
			"admin.tasks.cleanup.finishedBefore",
		);

		fireEvent.change(dateInput, { target: { value: "" } });
		expect(
			screen.getByText("admin.tasks.cleanup.invalidDescription"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: /admin\.tasks\.cleanup\.submit/ }),
		).toBeDisabled();

		fireEvent.click(
			screen.getByRole("button", { name: /admin\.tasks\.cleanup\.reset/ }),
		);
		expect(dateInput).not.toHaveValue("");
		fireEvent.change(dateInput, { target: { value: "2026-06-15T12:30" } });
		fireEvent.click(
			screen.getByRole("button", { name: /admin\.tasks\.cleanup\.submit/ }),
		);

		await waitFor(() =>
			expect(adminTaskServiceMock.cleanup).toHaveBeenCalledWith({
				finished_before: new Date("2026-06-15T12:30").toISOString(),
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			'admin.tasks.cleanup.success:{"count":3}',
		);
		await waitFor(() =>
			expect(
				screen.queryByRole("dialog", { name: "admin.tasks.cleanup.title" }),
			).not.toBeInTheDocument(),
		);
	});

	it("reports action failures and empty/error states with refresh", async () => {
		const failing = taskEntry({ id: 9, status: "pending", can_retry: false });
		adminTaskServiceMock.list
			.mockResolvedValueOnce(taskPage([failing]))
			.mockRejectedValueOnce(new Error("tasks down"))
			.mockResolvedValueOnce(taskPage([]));
		adminTaskServiceMock.cancel.mockRejectedValueOnce(
			new Error("cancel failed"),
		);
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", {
				exact: true,
				name: "admin.tasks.cancel",
			}),
		);
		await waitFor(() => expect(toastMock.error).toHaveBeenCalled());

		clickFirstRefresh();
		await waitFor(() =>
			expect(adminTaskServiceMock.list).toHaveBeenCalledTimes(2),
		);
		expect(screen.getAllByText("Texture preview").length).toBeGreaterThan(0);

		clickFirstRefresh();
		await waitFor(() =>
			expect(screen.getByText("admin.tasks.emptyTitle")).toBeInTheDocument(),
		);
	});

	it("shows the load error state when the first page fails and retries", async () => {
		adminTaskServiceMock.list
			.mockRejectedValueOnce(new Error("tasks down"))
			.mockResolvedValueOnce(taskPage([]));
		renderPage();

		expect(
			await screen.findByText("admin.tasks.loadErrorTitle"),
		).toBeInTheDocument();
		clickFirstRefresh();
		await waitFor(() =>
			expect(screen.getByText("admin.tasks.emptyTitle")).toBeInTheDocument(),
		);
	});
});
