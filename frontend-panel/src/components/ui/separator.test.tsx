import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Separator } from "./separator";

describe("Separator", () => {
	it("renders a horizontal separator by default with merged classes", () => {
		const { container } = render(<Separator className="custom-class" />);
		const separator = container.querySelector('[data-slot="separator"]');

		expect(separator).toBeInTheDocument();
		expect(separator).toHaveAttribute("data-orientation", "horizontal");
		expect(separator).toHaveAttribute("role", "separator");
		expect(separator).toHaveClass("bg-border", "custom-class");
	});

	it("passes vertical orientation and extra props through", () => {
		const { container } = render(
			<Separator
				aria-label="Section divider"
				className="h-4"
				orientation="vertical"
			/>,
		);
		const separator = container.querySelector('[data-slot="separator"]');

		expect(separator).toHaveAttribute("data-orientation", "vertical");
		expect(separator).toHaveAttribute("aria-label", "Section divider");
		expect(separator).toHaveAttribute("aria-orientation", "vertical");
	});
});
