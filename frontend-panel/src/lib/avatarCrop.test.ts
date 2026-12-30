import type { PixelCrop } from "react-image-crop";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cropAvatarImage, renderAvatarCropPreview } from "./avatarCrop";

const crop: PixelCrop = { height: 25, unit: "px", width: 25, x: 10, y: 5 };

function fakeImage(
	naturalWidth: number,
	naturalHeight: number,
	width = naturalWidth,
	height = naturalHeight,
) {
	return { height, naturalHeight, naturalWidth, width } as HTMLImageElement;
}

function fakeContext() {
	return {
		clearRect: vi.fn(),
		drawImage: vi.fn(),
		imageSmoothingEnabled: false,
		imageSmoothingQuality: "low",
		setTransform: vi.fn(),
	} as unknown as CanvasRenderingContext2D;
}

let originalToBlob: typeof HTMLCanvasElement.prototype.toBlob;
let originalGetContext: typeof HTMLCanvasElement.prototype.getContext;
let originalDevicePixelRatio: PropertyDescriptor | undefined;

beforeEach(() => {
	originalToBlob = HTMLCanvasElement.prototype.toBlob;
	originalGetContext = HTMLCanvasElement.prototype.getContext;
	originalDevicePixelRatio = Object.getOwnPropertyDescriptor(
		window,
		"devicePixelRatio",
	);
});

afterEach(() => {
	Object.defineProperty(HTMLCanvasElement.prototype, "toBlob", {
		configurable: true,
		value: originalToBlob,
		writable: true,
	});
	Object.defineProperty(HTMLCanvasElement.prototype, "getContext", {
		configurable: true,
		value: originalGetContext,
		writable: true,
	});
	if (originalDevicePixelRatio) {
		Object.defineProperty(window, "devicePixelRatio", originalDevicePixelRatio);
	} else {
		Reflect.deleteProperty(window, "devicePixelRatio");
	}
	vi.restoreAllMocks();
});

function installCanvas({
	blob = new Blob(["blob"], { type: "image/webp" }),
	context = fakeContext(),
}: {
	blob?: Blob | null;
	context?: CanvasRenderingContext2D | null;
} = {}) {
	const toBlob = vi.fn(
		(callback: BlobCallback, type?: string, _quality?: unknown) => {
			callback(blob ? new Blob([blob], { type: type ?? blob.type }) : null);
		},
	);
	Object.defineProperty(HTMLCanvasElement.prototype, "toBlob", {
		configurable: true,
		value: toBlob,
		writable: true,
	});
	Object.defineProperty(HTMLCanvasElement.prototype, "getContext", {
		configurable: true,
		value: vi.fn(() => context),
		writable: true,
	});
	return { context, toBlob };
}

describe("avatarCrop", () => {
	it("scales the displayed crop into source pixels and exports a square file", async () => {
		const context = fakeContext();
		const { toBlob } = installCanvas({ context });
		const image = fakeImage(200, 100, 100, 50);
		const file = new File(["raw"], "photo.png", { type: "image/png" });

		const output = await cropAvatarImage(image, file, crop);

		expect(output.name).toBe("photo-avatar.webp");
		expect(output.type).toBe("image/webp");
		expect(context.clearRect).toHaveBeenCalledWith(0, 0, 50, 50);
		expect(context.drawImage).toHaveBeenCalledWith(
			image,
			20,
			10,
			50,
			50,
			0,
			0,
			50,
			50,
		);
		expect(context.imageSmoothingEnabled).toBe(true);
		expect(context.imageSmoothingQuality).toBe("high");
		expect(toBlob).toHaveBeenCalledWith(
			expect.any(Function),
			"image/webp",
			0.92,
		);
	});

	it("honors output options, clamps negative coordinates, and names png/jpeg exports", async () => {
		const firstContext = fakeContext();
		installCanvas({ context: firstContext });
		const negativeCrop = {
			height: 0.2,
			unit: "px",
			width: 0.2,
			x: -50,
			y: -50,
		} as PixelCrop;
		const png = await cropAvatarImage(
			fakeImage(100, 100),
			new File(["raw"], "photo.jpg"),
			negativeCrop,
			{ maxOutputSize: 1, outputMimeType: "image/png" },
		);
		expect(png.name).toBe("photo-avatar.png");
		expect(png.type).toBe("image/png");
		expect(firstContext.drawImage).toHaveBeenCalledWith(
			expect.any(Object),
			0,
			0,
			1,
			1,
			0,
			0,
			1,
			1,
		);

		installCanvas();
		const jpeg = await cropAvatarImage(
			fakeImage(10, 10),
			new File(["raw"], ".hidden"),
			{ height: 10, unit: "px", width: 10, x: 0, y: 0 },
			{ outputMimeType: "image/jpeg", outputQuality: 0.5 },
		);
		expect(jpeg.name).toBe("avatar-avatar.jpg");
		expect(jpeg.type).toBe("image/jpeg");
	});

	it("rejects images with no measurable size and missing canvas support", async () => {
		installCanvas();
		await expect(
			cropAvatarImage(fakeImage(0, 100), new File(["raw"], "a.png"), crop),
		).rejects.toThrow("failed to measure the selected image");

		installCanvas({ context: null });
		await expect(
			cropAvatarImage(fakeImage(100, 100), new File(["raw"], "a.png"), crop),
		).rejects.toThrow("failed to prepare the avatar editor");
	});

	it("rejects when the canvas cannot export a blob", async () => {
		installCanvas({ blob: null });
		await expect(
			cropAvatarImage(fakeImage(100, 100), new File(["raw"], "a.png"), crop),
		).rejects.toThrow("failed to export cropped avatar");
	});

	it("renders a high-DPI preview canvas and ignores missing context", () => {
		Object.defineProperty(window, "devicePixelRatio", {
			configurable: true,
			value: 2,
		});
		const context = fakeContext();
		installCanvas({ context });
		const canvas = document.createElement("canvas");

		renderAvatarCropPreview(fakeImage(100, 100), canvas, crop, 96);

		expect(canvas.width).toBe(192);
		expect(canvas.height).toBe(192);
		expect(canvas.style.width).toBe("96px");
		expect(canvas.style.height).toBe("96px");
		expect(context.setTransform).toHaveBeenCalledWith(2, 0, 0, 2, 0, 0);
		expect(context.drawImage).toHaveBeenCalledWith(
			expect.any(Object),
			10,
			5,
			25,
			25,
			0,
			0,
			96,
			96,
		);

		installCanvas({ context: null });
		const fallbackCanvas = document.createElement("canvas");
		expect(() =>
			renderAvatarCropPreview(fakeImage(100, 100), fallbackCanvas, crop, 96),
		).not.toThrow();
		expect(fallbackCanvas.width).toBe(192);
	});
});
