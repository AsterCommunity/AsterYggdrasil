import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AdminNumberUnitInput } from "./AdminNumberUnitInput";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

const units = [
	{ labelKey: "unit.bytes", multiplier: 1, value: "B" as const },
	{ labelKey: "unit.kib", multiplier: 1024, value: "KiB" as const },
];

describe("AdminNumberUnitInput", () => {
	it("renders a label, numeric value, and translated unit, forwarding changes", async () => {
		const onValueChange = vi.fn();
		const onUnitChange = vi.fn();
		const { container } = render(
			<AdminNumberUnitInput
				id="quota"
				label="Quota"
				onUnitChange={onUnitChange}
				onValueChange={onValueChange}
				placeholder="0"
				unit="KiB"
				unitAriaLabel="Quota unit"
				units={units}
				value="12"
			/>,
		);

		expect(screen.getByLabelText("Quota")).toHaveValue(12);
		expect(
			screen.getByRole("combobox", { name: /Quota unit/ }),
		).toHaveTextContent("unit.kib");

		fireEvent.change(screen.getByLabelText("Quota"), {
			target: { value: "42" },
		});
		expect(onValueChange).toHaveBeenCalledWith("42");

		fireEvent.click(screen.getByRole("combobox", { name: "Quota unit" }));
		const option = await screen.findByRole("option", { name: "unit.bytes" });
		fireEvent.pointerDown(option);
		fireEvent.click(option);
		expect(onUnitChange).toHaveBeenCalledWith("B");
		expect(container.querySelector("p")).toBeNull();
	});

	it("shows validation state and error text", () => {
		render(
			<AdminNumberUnitInput
				errorMessage="Must be positive"
				invalid
				onUnitChange={vi.fn()}
				onValueChange={vi.fn()}
				placeholder="0"
				unit="B"
				unitAriaLabel="Unit"
				units={units}
				value=""
			/>,
		);

		expect(screen.getByRole("spinbutton")).toHaveAttribute(
			"aria-invalid",
			"true",
		);
		expect(screen.getByRole("combobox", { name: "Unit" })).toHaveAttribute(
			"aria-invalid",
			"true",
		);
		expect(screen.getByText("Must be positive")).toBeInTheDocument();
	});

	it("disables controls and falls back to the raw unit when it is not listed", () => {
		render(
			<AdminNumberUnitInput
				disabled
				onUnitChange={vi.fn()}
				onValueChange={vi.fn()}
				placeholder="0"
				unit="TiB"
				unitAriaLabel="Unit"
				units={units}
				value="5"
			/>,
		);

		expect(screen.getByRole("spinbutton")).toBeDisabled();
		expect(screen.getByRole("combobox", { name: "Unit" })).toBeDisabled();
		expect(screen.getByText("TiB")).toBeInTheDocument();
	});
});
