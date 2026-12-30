import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const clipboardState = vi.hoisted(() => ({
	copy: vi.fn(),
	copied: false,
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => (values ? `${key}:${JSON.stringify(values)}` : key),
	}),
}));

vi.mock("@/hooks/useClipboard", () => ({
	useClipboard: () => clipboardState,
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-icon={name} />,
}));

import { CopyField } from "./CopyField";

describe("CopyField", () => {
	it("renders a read-only value and copies it", () => {
		clipboardState.copied = false;
		render(
			<CopyField
				inputClassName="custom-input"
				label="Server URL"
				value="https://ygg.example.com/api/v1/profiles"
			/>,
		);

		const input = screen.getByDisplayValue(
			"https://ygg.example.com/api/v1/profiles",
		);
		expect(input).toHaveAttribute("readonly");
		expect(input).toHaveClass("custom-input");

		const copyButton = screen.getByRole("button", {
			name: 'common.copy:{"label":"Server URL"}',
		});
		expect(copyButton.querySelector('[data-icon="Copy"]')).toBeInTheDocument();
		fireEvent.click(copyButton);
		expect(clipboardState.copy).toHaveBeenCalledWith(
			"https://ygg.example.com/api/v1/profiles",
		);
	});

	it("shows the copied check icon and supports compact styling", () => {
		clipboardState.copied = true;
		const { container } = render(
			<CopyField compact label="API" value="/api/v1/profiles" />,
		);
		expect(container.querySelector('[data-icon="Check"]')).toBeInTheDocument();
		expect(screen.getByDisplayValue("/api/v1/profiles")).toHaveClass("h-8");
	});
});
