import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import "@/i18n";
import { LauncherSetupCard } from "./LauncherSetupCard";

function dragEventDataTransfer() {
	return {
		dropEffect: "none",
		effectAllowed: "none",
		setData: vi.fn(),
	};
}

describe("LauncherSetupCard", () => {
	it("turns into a playful drop target while dragging to the launcher", () => {
		render(<LauncherSetupCard />);

		const dragTarget = screen.getByRole("button", {
			name: /Drag to launcher/,
		});
		expect(dragTarget).toHaveAttribute("draggable", "true");

		fireEvent.dragStart(dragTarget, {
			dataTransfer: dragEventDataTransfer(),
		});

		expect(
			screen.getByRole("button", {
				name: /Toss me into the launcher window/,
			}),
		).toBeInTheDocument();
		expect(
			screen.getByText("Let go. The launcher will catch me."),
		).toBeInTheDocument();

		fireEvent.dragEnd(dragTarget);

		expect(
			screen.getByRole("button", { name: /Drag to launcher/ }),
		).toBeInTheDocument();
	});
});
