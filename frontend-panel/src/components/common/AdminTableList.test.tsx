import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
	AdminTableCell,
	AdminTableHead,
	AdminTableHeader,
	AdminTableRow,
} from "./AdminTable";
import { AdminTableList } from "./AdminTableList";

const headerRow = (
	<AdminTableHeader>
		<AdminTableRow>
			<AdminTableHead>Name</AdminTableHead>
		</AdminTableRow>
	</AdminTableHeader>
);

function renderList(
	loading: boolean,
	items: Array<{ id: number; name: string }>,
) {
	return render(
		<AdminTableList
			columns={1}
			emptyTitle="Empty"
			headerRow={headerRow}
			items={items}
			loading={loading}
			renderRow={(item) => (
				<AdminTableRow key={item.id}>
					<AdminTableCell>{item.name}</AdminTableCell>
				</AdminTableRow>
			)}
		/>,
	);
}

describe("AdminTableList", () => {
	it("shows the skeleton while the first page is loading", () => {
		const { container } = renderList(true, []);

		expect(
			container.querySelectorAll('[data-slot="skeleton"]').length,
		).toBeGreaterThan(0);
		expect(container.firstElementChild).toHaveAttribute("aria-busy", "true");
	});

	it("keeps existing rows mounted during a reload", () => {
		const { container, rerender } = renderList(false, [
			{ id: 1, name: "Alice" },
		]);
		expect(screen.getByText("Alice")).toBeInTheDocument();

		rerender(
			<AdminTableList
				columns={1}
				emptyTitle="Empty"
				headerRow={headerRow}
				items={[{ id: 1, name: "Alice" }]}
				loading
				renderRow={(item) => (
					<AdminTableRow key={item.id}>
						<AdminTableCell>{item.name}</AdminTableCell>
					</AdminTableRow>
				)}
			/>,
		);

		expect(screen.getByText("Alice")).toBeInTheDocument();
		expect(container.firstElementChild).toHaveAttribute("aria-busy", "true");
		expect(container.querySelectorAll('[data-slot="skeleton"]')).toHaveLength(
			0,
		);
	});
});
