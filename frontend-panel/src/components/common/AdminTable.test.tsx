import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
	AdminSortableTableHead,
	AdminTable,
	AdminTableBody,
	AdminTableCell,
	AdminTableHead,
	AdminTableHeader,
	AdminTableRow,
	AdminTableShell,
} from "./AdminTable";

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-icon={name} />,
}));

describe("AdminTable primitives", () => {
	it("renders the table shell and semantic table parts", () => {
		const { container } = render(
			<AdminTableShell className="shell-class">
				<AdminTable className="table-class">
					<AdminTableHeader>
						<AdminTableRow>
							<AdminTableHead>Name</AdminTableHead>
						</AdminTableRow>
					</AdminTableHeader>
					<AdminTableBody>
						<AdminTableRow>
							<AdminTableCell>Alice</AdminTableCell>
						</AdminTableRow>
					</AdminTableBody>
				</AdminTable>
			</AdminTableShell>,
		);

		expect(screen.getByRole("table")).toHaveClass("table-class");
		expect(
			screen.getByRole("columnheader", { name: "Name" }),
		).toBeInTheDocument();
		expect(screen.getByRole("cell", { name: "Alice" })).toBeInTheDocument();
		expect(container.querySelector(".shell-class")).toBeInTheDocument();
	});
});

describe("AdminSortableTableHead", () => {
	it("marks the active column and toggles ascending to descending", () => {
		const onSortChange = vi.fn();
		render(
			<table>
				<AdminSortableTableHead
					onSortChange={onSortChange}
					sortBy="name"
					sortKey="name"
					sortOrder="asc"
				>
					Name
				</AdminSortableTableHead>
			</table>,
		);

		const header = screen.getByRole("columnheader", { name: /Name/ });
		expect(header).toHaveAttribute("aria-sort", "ascending");
		expect(
			document.querySelector('[data-icon="SortAscending"]'),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: /Name/ }));
		expect(onSortChange).toHaveBeenCalledWith("name", "desc");
	});

	it("marks the active descending column and uses descending next ordering", () => {
		const onSortChange = vi.fn();
		render(
			<table>
				<AdminSortableTableHead
					onSortChange={onSortChange}
					sortBy="created"
					sortKey="created"
					sortOrder="desc"
				>
					Created
				</AdminSortableTableHead>
			</table>,
		);

		const header = screen.getByRole("columnheader", { name: /Created/ });
		expect(header).toHaveAttribute("aria-sort", "descending");
		expect(
			document.querySelector('[data-icon="SortDescending"]'),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: /Created/ }));
		expect(onSortChange).toHaveBeenCalledWith("created", "asc");
	});

	it("shows inactive columns without aria-sort and sorts ascending first", () => {
		const onSortChange = vi.fn();
		render(
			<table>
				<AdminSortableTableHead
					onSortChange={onSortChange}
					sortBy="created"
					sortKey="name"
					sortOrder="desc"
				>
					Name
				</AdminSortableTableHead>
			</table>,
		);

		expect(screen.getByRole("columnheader", { name: /Name/ })).toHaveAttribute(
			"aria-sort",
			"none",
		);
		expect(
			screen
				.getByRole("columnheader", { name: /Name/ })
				.querySelector("svg, [data-icon]"),
		).not.toBeNull();

		fireEvent.click(screen.getByRole("button", { name: /Name/ }));
		expect(onSortChange).toHaveBeenCalledWith("name", "asc");
	});
});
