import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { AuditLogPage } from "./AuditLogPage";

const listMock = vi.fn();
const adminUserGetMock = vi.hoisted(() => vi.fn());

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminUserService: { get: adminUserGetMock },
	};
});

describe("AuditLogPage", () => {
	beforeEach(() => {
		listMock.mockReset();
		listMock.mockResolvedValue({
			items: [],
			limit: 20,
			next_cursor: null,
			total: 0,
		});
	});

	function renderPage() {
		return render(
			<MemoryRouter>
				<AuditLogPage
					list={listMock}
					showActor={false}
					translationPrefix="account.auditPage"
				/>
			</MemoryRouter>,
		);
	}

	it("keeps search visible and entity filtering inside the filter popover", async () => {
		renderPage();

		const search = await screen.findByPlaceholderText("Filter by action code");
		expect(screen.queryByRole("combobox", { name: "Entity" })).toBeNull();

		fireEvent.click(screen.getByRole("button", { name: "Filters" }));
		expect(
			await screen.findByRole("combobox", { name: "Entity" }),
		).toBeInTheDocument();

		fireEvent.change(search, { target: { value: "auth.login" } });
		await waitFor(() => {
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: "auth.login" }),
				expect.any(AbortSignal),
			);
		});
	});

	it("shows the active filter count, clears filters and keeps search visible", async () => {
		renderPage();

		const search = await screen.findByPlaceholderText("Filter by action code");
		fireEvent.change(search, { target: { value: "auth.login" } });
		await waitFor(() => {
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: "auth.login" }),
				expect.any(AbortSignal),
			);
		});
		expect(search).toBeVisible();
		const filterTrigger = screen.getByRole("button", { name: /^Filters/ });
		expect(filterTrigger).toHaveTextContent("1");

		fireEvent.click(filterTrigger);
		const popover = await screen.findByTestId("audit-filter-popover");
		fireEvent.click(within(popover).getByRole("button", { name: "Clear" }));

		await waitFor(() => {
			expect(listMock).toHaveBeenLastCalledWith(
				expect.objectContaining({ action: undefined }),
				expect.any(AbortSignal),
			);
		});
		expect(search).toBeVisible();
		expect(search).toHaveValue("");
		expect(screen.getByRole("button", { name: "Filters" })).toHaveTextContent(
			"Filters",
		);
		await waitFor(() => {
			expect(screen.queryByRole("combobox", { name: "Entity" })).toBeNull();
		});
	});

	it("hydrates the audit actor avatar and display name from the admin user", async () => {
		listMock.mockResolvedValue({
			items: [
				{
					action: "user_login",
					created_at: "2026-06-20T00:00:00Z",
					entity_type: "user",
					id: 11,
					ip_address: "127.0.0.1",
					user: {
						email: "esap@example.com",
						id: 5,
						role: "admin",
						status: "active",
						username: "esap",
					},
					user_id: 5,
				},
			],
			limit: 20,
			next_cursor: null,
			total: 1,
		});
		adminUserGetMock.mockResolvedValue({
			email: "esap@example.com",
			id: 5,
			profile: {
				avatar: {
					source: "upload",
					url_512: "/admin/avatars/users/5/512?v=1",
					url_1024: "/admin/avatars/users/5/1024?v=1",
					version: 1,
				},
				display_name: "Esap Display",
			},
			role: "admin",
			status: "active",
			username: "esap",
		});
		render(
			<MemoryRouter>
				<AuditLogPage
					list={listMock}
					showActor
					translationPrefix="admin.auditPage"
				/>
			</MemoryRouter>,
		);

		expect(await screen.findByText("Esap Display")).toBeInTheDocument();
		expect(screen.getByText("@esap · #5")).toBeInTheDocument();
		expect(adminUserGetMock).toHaveBeenCalledWith(5, expect.any(AbortSignal));
		expect(
			document.querySelector('img[src*="/admin/avatars/users/5/512"]'),
		).not.toBeNull();
	});
});
