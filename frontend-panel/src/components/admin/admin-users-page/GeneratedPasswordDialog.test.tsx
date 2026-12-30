import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { GeneratedPasswordDialog } from "./GeneratedPasswordDialog";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => (values ? `${key}:${JSON.stringify(values)}` : key),
	}),
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-icon={name} />,
}));

function renderDialog(
	overrides: Partial<Parameters<typeof GeneratedPasswordDialog>[0]> = {},
) {
	const props = {
		onCopy: vi.fn(),
		onOpenChange: vi.fn(),
		open: true,
		password: "temporary-secret",
		username: "alex",
		...overrides,
	};
	return { ...render(<GeneratedPasswordDialog {...props} />), props };
}

describe("GeneratedPasswordDialog", () => {
	it("shows the generated password and copies it", () => {
		const { props } = renderDialog();

		expect(
			screen.getByText(
				'admin.users.generatedPasswordDialogDescription:{"username":"alex"}',
			),
		).toBeInTheDocument();
		expect(screen.getByLabelText("admin.users.generatedPassword")).toHaveValue(
			"temporary-secret",
		);
		expect(
			screen.getByLabelText("admin.users.generatedPassword"),
		).toHaveAttribute("readonly");

		fireEvent.click(
			screen.getByRole("button", { name: "admin.users.copyGeneratedPassword" }),
		);
		expect(props.onCopy).toHaveBeenCalledTimes(1);

		const closeButtons = screen.getAllByRole("button", {
			name: "common.close",
		});
		const footerClose = closeButtons.at(-1);
		if (!footerClose) throw new Error("Expected a close button");
		fireEvent.click(footerClose);
		expect(props.onOpenChange).toHaveBeenCalledWith(false);
	});

	it("disables copying when no password is available", () => {
		renderDialog({ password: null });
		expect(screen.getByLabelText("admin.users.generatedPassword")).toHaveValue(
			"",
		);
		expect(
			screen.getByRole("button", { name: "admin.users.copyGeneratedPassword" }),
		).toBeDisabled();
	});
});
