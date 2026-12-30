import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MinecraftPreview } from "./MinecraftPreview";

describe("MinecraftPreview", () => {
	it("renders the empty state when no texture URL exists", () => {
		render(<MinecraftPreview label="Preview" playerName="Steve" />);
		expect(screen.getByText("Preview")).toBeInTheDocument();
		expect(screen.getByText("Steve")).toBeInTheDocument();
		expect(screen.getByText("Upload a skin to preview")).toBeInTheDocument();
		expect(screen.queryByRole("img")).not.toBeInTheDocument();
	});

	it("prefers skin over cape and renders the chosen texture", () => {
		render(
			<MinecraftPreview
				label="Preview"
				skinUrl="/textures/skin.png"
				capeUrl="/textures/cape.png"
			/>,
		);
		const image = screen.getByRole("img", { name: "Preview" });
		expect(image).toHaveAttribute("src", "/textures/skin.png");
		expect(image).toHaveAttribute("crossorigin", "anonymous");
		expect(image).toHaveAttribute("draggable", "false");
		expect(screen.getByText("No skin texture")).toBeInTheDocument();
	});

	it("falls back to cape when skin is absent and supports headerless mode", () => {
		render(
			<MinecraftPreview
				capeUrl="/textures/cape.png"
				label="Preview"
				showHeader={false}
			/>,
		);
		expect(screen.queryByText("Preview")).not.toBeInTheDocument();
		expect(screen.getByRole("img", { name: "Preview" })).toHaveAttribute(
			"src",
			"/textures/cape.png",
		);
	});

	it("shows the failed state when the selected image errors", () => {
		render(
			<MinecraftPreview
				label="Preview"
				skinUrl="/textures/broken.png"
				emptyTitle="Nothing"
				failedTitle="Broken"
				failedDescription="Could not load"
			/>,
		);
		fireEvent.error(screen.getByRole("img", { name: "Preview" }));
		expect(screen.queryByRole("img")).not.toBeInTheDocument();
		expect(screen.getByText("Broken")).toBeInTheDocument();
		expect(screen.getByText("Could not load")).toBeInTheDocument();
	});

	it("renders the decorative showcase backdrop only in showcase variant", () => {
		const { unmount } = render(
			<MinecraftPreview
				label="Preview"
				skinUrl="/textures/skin.png"
				variant="showcase"
			/>,
		);
		expect(screen.getByTestId("preview-showcase-backdrop")).toBeInTheDocument();
		unmount();

		render(<MinecraftPreview label="Preview" skinUrl="/textures/skin.png" />);
		expect(
			screen.queryByTestId("preview-showcase-backdrop"),
		).not.toBeInTheDocument();
	});
});
