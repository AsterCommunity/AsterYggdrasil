import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FilterToolbar } from "@/components/common/FilterToolbar";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string) => key,
	}),
}));

function filterTrigger() {
	return screen.getByRole("button", { name: /^admin\.showFilters/ });
}

describe("FilterToolbar", () => {
	it("keeps the search field visible and wires its value", () => {
		const onChange = vi.fn();
		render(
			<FilterToolbar
				activeFilterCount={0}
				search={{ value: "alice", onChange, placeholder: "Search users" }}
			>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		const search = screen.getByPlaceholderText("Search users");
		expect(search).toHaveValue("alice");
		expect(screen.queryByLabelText("role")).not.toBeInTheDocument();

		fireEvent.change(search, { target: { value: "bob" } });

		expect(onChange).toHaveBeenCalledWith("bob");
	});

	it("opens and closes the filter popover from the filter button", async () => {
		render(
			<FilterToolbar activeFilterCount={0}>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		expect(filterTrigger()).toHaveAttribute("aria-expanded", "false");
		expect(screen.queryByLabelText("role")).not.toBeInTheDocument();

		fireEvent.click(filterTrigger());

		expect(filterTrigger()).toHaveAttribute("aria-expanded", "true");
		expect(await screen.findByLabelText("role")).toBeInTheDocument();

		fireEvent.click(filterTrigger());

		await waitFor(() => {
			expect(screen.queryByLabelText("role")).not.toBeInTheDocument();
		});
	});

	it("shows the active filter count and clears filters from the popover", async () => {
		const onResetFilters = vi.fn();
		render(
			<FilterToolbar activeFilterCount={2} onResetFilters={onResetFilters}>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		expect(filterTrigger()).toHaveTextContent("admin.showFilters");
		expect(screen.getByText("2")).toBeInTheDocument();

		fireEvent.click(filterTrigger());
		expect(await screen.findByLabelText("role")).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "admin.clearFilters" }));

		expect(onResetFilters).toHaveBeenCalledTimes(1);
		await waitFor(() => {
			expect(screen.queryByLabelText("role")).not.toBeInTheDocument();
		});
	});

	it("omits the clear action without active filters or a reset callback", async () => {
		const { unmount } = render(
			<FilterToolbar activeFilterCount={1}>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		fireEvent.click(filterTrigger());
		expect(await screen.findByLabelText("role")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "admin.clearFilters" }),
		).toBeNull();

		unmount();
		render(
			<FilterToolbar activeFilterCount={0} onResetFilters={vi.fn()}>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		fireEvent.click(filterTrigger());
		expect(await screen.findByLabelText("role")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "admin.clearFilters" }),
		).toBeNull();
		expect(screen.queryByText("0")).toBeNull();
	});

	it("renders a filter button without a search field", async () => {
		render(
			<FilterToolbar activeFilterCount={0}>
				<input aria-label="status" />
			</FilterToolbar>,
		);

		expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();
		expect(screen.queryByRole("textbox")).not.toBeInTheDocument();

		fireEvent.click(filterTrigger());
		expect(await screen.findByLabelText("status")).toBeInTheDocument();
	});

	it("renders only the search field when no filter fields are provided", () => {
		render(
			<FilterToolbar
				search={{ value: "", onChange: vi.fn(), placeholder: "Search" }}
			/>,
		);

		expect(screen.getByPlaceholderText("Search")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: /^admin\.showFilters/ }),
		).toBeNull();
	});

	it("supports a controlled open state", async () => {
		const onOpenChange = vi.fn();
		const { rerender } = render(
			<FilterToolbar
				activeFilterCount={0}
				open={false}
				onOpenChange={onOpenChange}
			>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		fireEvent.click(filterTrigger());

		expect(onOpenChange).toHaveBeenCalledWith(true);
		expect(screen.queryByLabelText("role")).not.toBeInTheDocument();

		rerender(
			<FilterToolbar activeFilterCount={0} open onOpenChange={onOpenChange}>
				<input aria-label="role" />
			</FilterToolbar>,
		);

		expect(await screen.findByLabelText("role")).toBeInTheDocument();
		expect(filterTrigger()).toHaveAttribute("aria-expanded", "true");
	});
});
