import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MinecraftCapeAvatar } from "./MinecraftCapeAvatar";

describe("MinecraftCapeAvatar", () => {
	it("crops only the cape front face from the given cape URL", () => {
		render(
			<MinecraftCapeAvatar
				capeUrl="/textures/cape.png"
				name="Stage Cape"
				testId="cape-avatar"
				imageTestId="cape-avatar-image"
			/>,
		);

		const avatar = screen.getByTestId("cape-avatar");
		expect(avatar).toHaveAttribute("title", "Stage Cape");
		expect(avatar).toHaveAttribute("aria-hidden", "true");
		const image = screen.getByTestId("cape-avatar-image");
		expect(image).toHaveAttribute("src", "/textures/cape.png");
		expect(image).toHaveAttribute("alt", "");
		expect(image).toHaveAttribute("crossorigin", "anonymous");
		expect(image).toHaveAttribute("draggable", "false");
		expect(image).toHaveClass(
			"h-[200%]",
			"w-[640%]",
			"[image-rendering:pixelated]",
		);
		expect(image.style.transform).toBe("translate(-1.5625%, -3.125%)");
		expect(image.parentElement).toHaveAttribute(
			"data-slot",
			"minecraft-cape-face",
		);
		expect(image.parentElement).toHaveClass("aspect-[10/16]");
	});

	it("renders the cape fallback when no URL is available", () => {
		render(<MinecraftCapeAvatar capeUrl={null} name="No Cape" testId="cape" />);

		expect(screen.getByTestId("cape")).toHaveAttribute("title", "No Cape");
		expect(screen.queryByRole("img")).not.toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="minecraft-cape-avatar-fallback"]'),
		).toBeInTheDocument();
	});

	it("renders the fallback for an empty URL string", () => {
		render(<MinecraftCapeAvatar capeUrl="" name="Empty Cape" testId="cape" />);

		expect(screen.queryByRole("img")).not.toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="minecraft-cape-avatar-fallback"]'),
		).toBeInTheDocument();
	});

	it("falls back after an image error and recovers for a different URL", () => {
		const { rerender } = render(
			<MinecraftCapeAvatar
				capeUrl="/textures/broken.png"
				name="Cape"
				testId="cape"
				imageTestId="cape-image"
			/>,
		);

		fireEvent.error(screen.getByTestId("cape-image"));
		expect(screen.queryByTestId("cape-image")).not.toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="minecraft-cape-avatar-fallback"]'),
		).toBeInTheDocument();

		// Re-rendering with the same failed URL keeps the fallback.
		rerender(
			<MinecraftCapeAvatar
				capeUrl="/textures/broken.png"
				name="Cape"
				testId="cape"
				imageTestId="cape-image"
			/>,
		);
		expect(screen.queryByTestId("cape-image")).not.toBeInTheDocument();

		rerender(
			<MinecraftCapeAvatar
				capeUrl="/textures/fixed.png"
				name="Cape"
				testId="cape"
				imageTestId="cape-image"
			/>,
		);
		expect(screen.getByTestId("cape-image")).toHaveAttribute(
			"src",
			"/textures/fixed.png",
		);
	});

	it("passes absolute cape URLs through unchanged", () => {
		render(
			<MinecraftCapeAvatar
				capeUrl="https://cdn.example.test/cape.png"
				name="Remote Cape"
				testId="cape"
				imageTestId="cape-image"
			/>,
		);

		expect(screen.getByTestId("cape-image")).toHaveAttribute(
			"src",
			"https://cdn.example.test/cape.png",
		);
	});
});
