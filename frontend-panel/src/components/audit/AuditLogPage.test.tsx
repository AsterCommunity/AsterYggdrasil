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
});
