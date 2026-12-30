import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
	Select,
	SelectContent,
	SelectGroup,
	SelectItem,
	SelectLabel,
	SelectSeparator,
	SelectTrigger,
	SelectValue,
} from "./select";

describe("Select", () => {
	it("opens, shows groups/labels/separators, and selects an item", async () => {
		const onValueChange = vi.fn();
		render(
			<div>
				<Select
					items={[
						{ label: "Alpha", value: "a" },
						{ label: "Beta", value: "b" },
						{ label: "Gamma", value: "c" },
					]}
					onValueChange={onValueChange}
					value="a"
				>
					<SelectTrigger aria-label="Choice" width="fit">
						<SelectValue />
					</SelectTrigger>
					<SelectContent align="start">
						<SelectGroup>
							<SelectLabel>Group label</SelectLabel>
							<SelectItem value="a">Alpha</SelectItem>
							<SelectItem value="b">Beta</SelectItem>
						</SelectGroup>
						<SelectSeparator />
						<SelectItem disabled value="c">
							Gamma
						</SelectItem>
					</SelectContent>
				</Select>
			</div>,
		);

		const trigger = screen.getByRole("combobox", { name: "Choice" });
		expect(trigger).toHaveTextContent("Alpha");
		fireEvent.click(trigger);

		expect(await screen.findByText("Group label")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="select-separator"]'),
		).toBeInTheDocument();
		expect(screen.getByRole("option", { name: "Gamma" })).toHaveAttribute(
			"aria-disabled",
			"true",
		);

		const beta = screen.getByRole("option", { name: "Beta" });
		fireEvent.pointerDown(beta);
		fireEvent.click(beta);
		expect(onValueChange.mock.calls[0]?.[0]).toBe("b");
	});
});
