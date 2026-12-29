import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ConfirmDialog } from "./ConfirmDialog";

function renderDialog(variant?: "default" | "destructive") {
	return render(
		<ConfirmDialog
			open
			title="Delete?"
			description="This cannot be undone."
			cancelLabel="Cancel"
			confirmLabel="Delete"
			variant={variant}
			onConfirm={vi.fn()}
			onOpenChange={vi.fn()}
		/>,
	);
}

describe("ConfirmDialog", () => {
	it("marks the consequence copy as destructive in destructive dialogs", () => {
		renderDialog("destructive");

		expect(screen.getByText("This cannot be undone.")).toHaveClass(
			"text-destructive",
		);
	});

	it("keeps the description neutral in default dialogs", () => {
		renderDialog();

		expect(screen.getByText("This cannot be undone.")).not.toHaveClass(
			"text-destructive",
		);
	});
});
