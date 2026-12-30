import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TextureLibraryTextureAvatar } from "./TextureLibraryTextureAvatar";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string, values?: Record<string, unknown>) =>
			values ? `${key} ${JSON.stringify(values)}` : key,
	}),
}));

const objectUrls: string[] = [];
let objectUrlCounter = 0;

beforeEach(() => {
	objectUrls.length = 0;
	vi.stubGlobal("URL", {
		...URL,
		createObjectURL: vi.fn(() => {
			objectUrlCounter += 1;
			const url = `blob:test-${objectUrlCounter}`;
			objectUrls.push(url);
			return url;
		}),
		revokeObjectURL: vi.fn(),
	});
	vi.spyOn(globalThis, "fetch").mockResolvedValue({
		ok: true,
		status: 200,
		blob: async () => new Blob(["png-bytes"], { type: "image/png" }),
	} as Response);
});

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("TextureLibraryTextureAvatar", () => {
	it("renders skin textures through the player avatar preview", async () => {
		render(
			<TextureLibraryTextureAvatar
				texture={{
					id: 12,
					name: "Slim Skin",
					preview_url: "/textures/slim-preview.png",
					texture_type: "skin",
					url: "/textures/slim.png",
				}}
				testId="texture-avatar"
				imageTestId="texture-avatar-image"
			/>,
		);

		expect(screen.getByTestId("texture-avatar")).toBeInTheDocument();
		expect(screen.getByTestId("texture-avatar-image")).toHaveAttribute(
			"src",
			"/textures/slim.png",
		);
		expect(screen.getByTestId("texture-avatar")).toHaveAttribute(
			"title",
			"Slim Skin",
		);
		// Skins never fetch the generated preview; the avatar renders the raw
		// texture through the player preview path.
		expect(screen.getByTestId("texture-avatar-image")).toHaveAttribute(
			"src",
			"/textures/slim.png",
		);
		await waitFor(() => {
			expect(globalThis.fetch).not.toHaveBeenCalled();
		});
	});

	it("renders cape textures through the front-face crop from the raw texture", async () => {
		render(
			<TextureLibraryTextureAvatar
				texture={{
					id: 13,
					name: "Red Cape",
					texture_type: "cape",
					url: "/textures/cape.png",
				}}
				testId="texture-avatar"
				imageTestId="texture-avatar-image"
			/>,
		);

		expect(screen.getByTestId("texture-avatar")).toHaveAttribute(
			"title",
			"Red Cape",
		);
		const image = screen.getByTestId("texture-avatar-image");
		expect(image).toHaveAttribute("src", "/textures/cape.png");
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
		expect(globalThis.fetch).not.toHaveBeenCalled();
	});

	it("localizes the avatar title when the texture has no name", () => {
		render(
			<TextureLibraryTextureAvatar
				texture={{
					id: 14,
					name: "",
					texture_type: "skin",
					url: "/textures/unnamed.png",
				}}
				testId="texture-avatar"
				imageTestId="texture-avatar-image"
			/>,
		);

		expect(screen.getByTestId("texture-avatar")).toHaveAttribute(
			"title",
			'wardrobe.texturePreviewAlt {"type":"wardrobe.type.skin"}',
		);
	});

	it("falls back to the cape icon when a cape image fails to load", () => {
		render(
			<TextureLibraryTextureAvatar
				texture={{
					id: 15,
					name: "Broken Cape",
					texture_type: "cape",
					url: "/textures/broken-cape.png",
				}}
				testId="texture-avatar"
				imageTestId="texture-avatar-image"
			/>,
		);

		fireEvent.error(screen.getByTestId("texture-avatar-image"));

		expect(
			screen.queryByTestId("texture-avatar-image"),
		).not.toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="minecraft-cape-avatar-fallback"]'),
		).toBeInTheDocument();
	});
});
