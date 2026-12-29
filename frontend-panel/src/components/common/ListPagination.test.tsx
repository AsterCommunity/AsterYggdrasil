import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ListPagination } from "./ListPagination";

describe("ListPagination", () => {
	it("renders the page summary and navigates with the prev/next buttons", () => {
		const onNext = vi.fn();
		const onPrevious = vi.fn();
		render(
			<ListPagination
				currentPage={2}
				nextDisabled={false}
				onNext={onNext}
				onPrevious={onPrevious}
				pageSize={10}
				prevDisabled={false}
				total={21}
				totalPages={3}
			/>,
		);

		expect(screen.getByText("21 entries · Page 2 / 3")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
		fireEvent.click(screen.getByRole("button", { name: "Next page" }));
		expect(onPrevious).toHaveBeenCalledTimes(1);
		expect(onNext).toHaveBeenCalledTimes(1);
	});

	it("disables prev/next at the bounds and ignores clicks", () => {
		const onNext = vi.fn();
		const onPrevious = vi.fn();
		render(
			<ListPagination
				currentPage={1}
				nextDisabled
				onNext={onNext}
				onPrevious={onPrevious}
				pageSize={10}
				prevDisabled
				total={21}
				totalPages={3}
			/>,
		);

		const previous = screen.getByRole("button", { name: "Previous page" });
		const next = screen.getByRole("button", { name: "Next page" });
		expect(previous).toBeDisabled();
		expect(next).toBeDisabled();
		fireEvent.click(previous);
		fireEvent.click(next);
		expect(onPrevious).not.toHaveBeenCalled();
		expect(onNext).not.toHaveBeenCalled();
	});

	it("renders nothing when the list has no entries", () => {
		render(
			<ListPagination
				currentPage={1}
				nextDisabled
				onNext={vi.fn()}
				onPrevious={vi.fn()}
				pageSize={10}
				prevDisabled
				total={0}
				totalPages={1}
			/>,
		);

		expect(screen.queryByRole("button")).not.toBeInTheDocument();
		expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
	});

	it("offers the numeric page-size options and reports the chosen size as a number", async () => {
		const onPageSizeChange = vi.fn();
		render(
			<ListPagination
				currentPage={1}
				nextDisabled={false}
				onNext={vi.fn()}
				onPageSizeChange={onPageSizeChange}
				onPrevious={vi.fn()}
				pageSize={10}
				pageSizeOptions={[10, 20]}
				prevDisabled
				total={21}
				totalPages={3}
			/>,
		);

		const trigger = screen.getByRole("combobox", { name: "Page size" });
		expect(trigger).toHaveTextContent("10 / page");
		fireEvent.click(trigger);
		expect(
			await screen.findByRole("option", { name: "10 / page" }),
		).toBeInTheDocument();
		const option20 = screen.getByRole("option", { name: "20 / page" });
		fireEvent.pointerDown(option20);
		fireEvent.click(option20);

		expect(onPageSizeChange).toHaveBeenCalledWith(20);
	});

	it("hides the page-size selector when there is no choice to make", () => {
		const { rerender } = render(
			<ListPagination
				currentPage={1}
				nextDisabled
				onNext={vi.fn()}
				onPrevious={vi.fn()}
				pageSize={20}
				pageSizeOptions={[20]}
				prevDisabled
				total={3}
				totalPages={1}
			/>,
		);
		expect(screen.queryByRole("combobox")).not.toBeInTheDocument();

		rerender(
			<ListPagination
				currentPage={1}
				nextDisabled
				onNext={vi.fn()}
				onPrevious={vi.fn()}
				pageSize={20}
				prevDisabled
				total={3}
				totalPages={1}
			/>,
		);
		expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
	});
});
