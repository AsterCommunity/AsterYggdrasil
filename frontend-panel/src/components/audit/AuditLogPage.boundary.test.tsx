import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { createAuditEntry, createAuditLogPage } from "@/test/fixtures";
import type {
	AuditLogEntry,
	AuditLogPage as AuditLogPageData,
} from "@/types/api";
import { AuditLogPage } from "./AuditLogPage";

const listMock =
	vi.fn<
		(
			query: Record<string, unknown>,
			signal: AbortSignal,
		) => Promise<AuditLogPageData>
	>();
const exportCsvMock = vi.fn<(...args: unknown[]) => Promise<void>>();
const adminUserGetMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminUserService: { ...actual.adminUserService, get: adminUserGetMock },
	};
});

vi.mock("sonner", () => ({
	toast: toastMock,
}));

function renderPage({
	exportCsv,
	showActor = false,
	translationPrefix = "admin.auditPage",
}: {
	exportCsv?: typeof exportCsvMock;
	showActor?: boolean;
	translationPrefix?: "account.auditPage" | "admin.auditPage";
} = {}) {
	return render(
		<MemoryRouter>
			<AuditLogPage
				exportCsv={exportCsv}
				list={listMock}
				showActor={showActor}
				translationPrefix={translationPrefix}
			/>
		</MemoryRouter>,
	);
}

function entry(overrides: Partial<AuditLogEntry> = {}): AuditLogEntry {
	return createAuditEntry({
		action: "user_login",
		created_at: "2026-06-20T00:00:00Z",
		entity_type: "user",
		id: 21,
		ip_address: "127.0.0.1",
		...overrides,
	});
}

function emptyPage(): AuditLogPageData {
	return createAuditLogPage([], { limit: 20, next_cursor: null, total: 0 });
}

describe("AuditLogPage boundary behavior", () => {
	beforeEach(() => {
		listMock.mockReset();
		exportCsvMock.mockReset();
		adminUserGetMock.mockReset();
		toastMock.error.mockReset();
		toastMock.success.mockReset();
		listMock.mockResolvedValue(emptyPage());
	});

	it("exports CSV with the active filters and ignores clicks while exporting", async () => {
		let resolveExport: () => void = () => undefined;
		exportCsvMock.mockReturnValue(
			new Promise<void>((resolve) => {
				resolveExport = resolve;
			}),
		);
		renderPage({ exportCsv: exportCsvMock });

		const search = await screen.findByPlaceholderText("Filter by action code");
		fireEvent.change(search, { target: { value: "auth.login" } });
		fireEvent.click(screen.getByRole("button", { name: /^Filters/ }));
		fireEvent.click(await screen.findByRole("combobox", { name: "Entity" }));
		const userOption = await screen.findByRole("option", { name: "User" });
		fireEvent.pointerDown(userOption);
		fireEvent.click(userOption);
		await waitFor(() => {
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: "auth.login", entity_type: "user" }),
				expect.any(AbortSignal),
			);
		});
		expect(screen.getByRole("button", { name: /^Filters/ })).toHaveTextContent(
			"2",
		);

		const exportButton = screen.getByRole("button", { name: "Export CSV" });
		fireEvent.click(exportButton);
		fireEvent.click(exportButton);

		expect(exportCsvMock).toHaveBeenCalledTimes(1);
		expect(exportCsvMock).toHaveBeenCalledWith({
			action: "auth.login",
			entity_type: "user",
		});
		expect(exportButton).toBeDisabled();

		resolveExport();
		await waitFor(() => expect(exportButton).not.toBeDisabled());
	});

	it("reports export failures and re-enables the export button", async () => {
		exportCsvMock.mockRejectedValue(new Error("export failed"));
		renderPage({ exportCsv: exportCsvMock });

		const exportButton = await screen.findByRole("button", {
			name: "Export CSV",
		});
		fireEvent.click(exportButton);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("export failed"),
		);
		expect(exportCsvMock).toHaveBeenCalledWith({
			action: undefined,
			entity_type: undefined,
		});
		expect(exportButton).not.toBeDisabled();
	});

	it("pages through cursors, goes back, and changes the page size", async () => {
		listMock.mockImplementation(async (query) => {
			if (query.after_id === 21) {
				return createAuditLogPage([entry({ id: 20 })], {
					limit: 20,
					next_cursor: null,
					total: 2,
				});
			}
			if (query.limit === 50) {
				return createAuditLogPage([entry({ id: 21 })], {
					limit: 50,
					next_cursor: null,
					total: 1,
				});
			}
			return createAuditLogPage([entry({ id: 21 })], {
				limit: 20,
				next_cursor: { id: 21, value: "2026-06-20T00:00:00Z" },
				total: 2,
			});
		});
		renderPage();

		expect(await screen.findByText("#21")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Next page" }));
		expect(await screen.findByText("#20")).toBeInTheDocument();
		expect(listMock).toHaveBeenLastCalledWith(
			expect.objectContaining({
				after_created_at: "2026-06-20T00:00:00Z",
				after_id: 21,
			}),
			expect.any(AbortSignal),
		);

		fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
		expect(await screen.findByText("#21")).toBeInTheDocument();
		expect(listMock).toHaveBeenLastCalledWith(
			expect.objectContaining({ after_id: undefined }),
			expect.any(AbortSignal),
		);

		fireEvent.click(screen.getByRole("combobox", { name: "Page size" }));
		const fiftyOption = await screen.findByRole("option", {
			name: "50 / page",
		});
		fireEvent.pointerDown(fiftyOption);
		fireEvent.click(fiftyOption);
		await waitFor(() => {
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ limit: 50 }),
				expect.any(AbortSignal),
			);
		});
	});

	it("renders the filtered empty state and resets filters from its action", async () => {
		const search = "auth.unknown";
		listMock.mockResolvedValue(emptyPage());
		renderPage();

		fireEvent.change(
			await screen.findByPlaceholderText("Filter by action code"),
			{
				target: { value: search },
			},
		);
		await waitFor(() =>
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: search }),
				expect.any(AbortSignal),
			),
		);
		expect(
			await screen.findByText("No matching audit logs"),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Clear" }));
		await waitFor(() =>
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: undefined }),
				expect.any(AbortSignal),
			),
		);
		expect(await screen.findByText("No audit logs")).toBeInTheDocument();
	});

	it("shows the load error state with a working refresh retry", async () => {
		listMock
			.mockRejectedValueOnce(new Error("audit offline"))
			.mockResolvedValueOnce(emptyPage());
		renderPage();

		expect(
			await screen.findByText("Failed to load audit logs"),
		).toBeInTheDocument();
		expect(screen.getByText("audit offline")).toBeInTheDocument();
		fireEvent.click(
			screen.getAllByRole("button", { name: "Refresh" })[0] as HTMLElement,
		);

		expect(await screen.findByText("No audit logs")).toBeInTheDocument();
		expect(listMock).toHaveBeenCalledTimes(2);
	});

	it("keeps loaded rows visible when a refresh fails", async () => {
		listMock
			.mockResolvedValueOnce(
				createAuditLogPage([entry({ id: 31 })], {
					limit: 20,
					next_cursor: null,
					total: 1,
				}),
			)
			.mockRejectedValueOnce(new Error("refresh offline"));
		renderPage();

		expect(await screen.findByText("#31")).toBeInTheDocument();
		fireEvent.click(
			screen.getAllByRole("button", { name: "Refresh" })[0] as HTMLElement,
		);

		await waitFor(() => expect(listMock).toHaveBeenCalledTimes(2));
		expect(screen.getByText("#31")).toBeInTheDocument();
		expect(
			screen.queryByText("Failed to load audit logs"),
		).not.toBeInTheDocument();
	});

	it("renders system and missing actor rows with optional entity, detail, and IP fields", async () => {
		listMock.mockResolvedValue(
			createAuditLogPage(
				[
					entry({
						entity_id: null,
						id: 41,
						ip_address: null,
						user: null,
						user_id: 0,
					}),
					entry({
						entity_id: 77,
						id: 42,
						ip_address: "10.0.0.1",
						presentation: {
							detail: {
								code: "tasks_cleanup_finished",
								params: { removed: 3 },
							},
						},
						user: {
							email: "ghost@example.com",
							id: 0,
							role: "user",
							status: "active",
							username: "ghost",
						},
						user_id: 0,
					}),
				],
				{ limit: 20, next_cursor: null, total: 2 },
			),
		);
		renderPage({ showActor: true });

		expect(await screen.findByText("#41")).toBeInTheDocument();
		expect(screen.getByText("System")).toBeInTheDocument();
		expect(screen.getByText("No additional detail")).toBeInTheDocument();
		expect(screen.getByText("---")).toBeInTheDocument();
		expect(screen.getByText("#42")).toBeInTheDocument();
		expect(screen.getByText("#77")).toBeInTheDocument();
		expect(screen.getByText("Cleaned 3 task records")).toBeInTheDocument();
		expect(screen.getByText("10.0.0.1")).toBeInTheDocument();
		expect(screen.getByText("ghost")).toBeInTheDocument();
		expect(adminUserGetMock).not.toHaveBeenCalled();
	});

	it("uses the fallback username and id when the actor lookup misses", async () => {
		adminUserGetMock.mockRejectedValue(new Error("not found"));
		listMock.mockResolvedValue(
			createAuditLogPage(
				[
					entry({
						id: 51,
						user: {
							email: "alice@example.com",
							id: 9,
							role: "user",
							status: "active",
							username: "alice",
						},
						user_id: 9,
					}),
				],
				{ limit: 20, next_cursor: null, total: 1 },
			),
		);
		renderPage({ showActor: true });

		expect(await screen.findByText("alice")).toBeInTheDocument();
		expect(screen.getByText("#9")).toBeInTheDocument();
		expect(adminUserGetMock).toHaveBeenCalledWith(9, expect.any(AbortSignal));
	});
});
