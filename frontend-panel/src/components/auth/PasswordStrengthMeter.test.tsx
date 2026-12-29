import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PasswordStrengthMeter } from "./PasswordStrengthMeter";

function activeSegments(container: HTMLElement) {
	return Array.from(
		container.querySelectorAll("span.rounded-full.transition-colors"),
	);
}

describe("PasswordStrengthMeter", () => {
	it.each([
		{
			expectedClass: "bg-destructive",
			expectedTextClass: "text-destructive",
			score: 0,
			value: "Weak",
		},
		{
			expectedClass: "bg-destructive",
			expectedTextClass: "text-destructive",
			score: 1,
			value: "Weak",
		},
		{
			expectedClass: "bg-warning",
			expectedTextClass: "text-warning",
			score: 2,
			value: "Medium",
		},
		{
			expectedClass: "bg-warning",
			expectedTextClass: "text-warning",
			score: 3,
			value: "Medium",
		},
		{
			expectedClass: "bg-success",
			expectedTextClass: "text-success",
			score: 4,
			value: "Strong",
		},
		{
			expectedClass: "bg-success",
			expectedTextClass: "text-success",
			score: 5,
			value: "Strong",
		},
	])(
		"uses $expectedClass for active segments at score $score",
		({ expectedClass, expectedTextClass, score, value }) => {
			const { container } = render(
				<PasswordStrengthMeter
					label="Password strength"
					value={value}
					score={score}
				/>,
			);

			const segments = activeSegments(container);
			const activeCount = Math.min(score, 4);

			expect(screen.getByText(value)).toHaveClass(expectedTextClass);
			for (const segment of segments.slice(0, activeCount)) {
				expect(segment).toHaveClass(expectedClass);
			}
			for (const segment of segments.slice(activeCount)) {
				expect(segment).toHaveClass("bg-muted-foreground/20");
				expect(segment).not.toHaveClass(expectedClass);
			}
		},
	);
});
