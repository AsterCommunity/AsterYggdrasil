import { afterEach, describe, expect, it, vi } from "vitest";
import {
	detectMinecraftTextureFromFile,
	detectTextureTypeFromPixels,
} from "./minecraftTextureDetection";

function blankPixels(width: number, height: number) {
	return {
		data: new Uint8ClampedArray(width * height * 4),
		height,
		width,
	};
}

function paintRect(
	pixels: ReturnType<typeof blankPixels>,
	x0: number,
	y0: number,
	w: number,
	h: number,
	alpha = 255,
) {
	for (let y = y0; y < y0 + h; y += 1) {
		for (let x = x0; x < x0 + w; x += 1) {
			pixels.data[(y * pixels.width + x) * 4 + 3] = alpha;
		}
	}
}

function mockBitmap(width: number, height: number) {
	return {
		width,
		height,
		close: vi.fn(),
	} as unknown as ImageBitmap;
}

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("detectMinecraftTextureFromFile", () => {
	it("returns null when createImageBitmap is unavailable", async () => {
		vi.stubGlobal("createImageBitmap", undefined);
		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toBeNull();
	});

	it("returns null outside a browser document", async () => {
		vi.stubGlobal("createImageBitmap", vi.fn());
		vi.stubGlobal("document", undefined);
		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toBeNull();
	});

	it("detects a skin and its model from decoded canvas pixels", async () => {
		const bitmap = mockBitmap(64, 64);
		const createBitmapMock = vi.fn().mockResolvedValue(bitmap);
		vi.stubGlobal("createImageBitmap", createBitmapMock);
		const pixels = blankPixels(64, 64);
		paintRect(pixels, 51, 20, 3, 12);
		paintRect(pixels, 43, 52, 3, 12);
		paintRect(pixels, 44, 20, 3, 12);
		paintRect(pixels, 36, 52, 3, 12);
		const drawImage = vi.fn();
		const getImageData = vi.fn(() => ({
			data: pixels.data,
			height: pixels.height,
			width: pixels.width,
		}));
		const getContext = vi
			.spyOn(HTMLCanvasElement.prototype, "getContext")
			.mockReturnValue({
				drawImage,
				getImageData,
			} as unknown as CanvasRenderingContext2D);

		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toEqual({ model: "slim", textureType: "skin" });

		expect(createBitmapMock).toHaveBeenCalledTimes(1);
		expect(getContext).toHaveBeenCalledWith("2d", {
			willReadFrequently: true,
		});
		expect(drawImage).toHaveBeenCalledWith(bitmap, 0, 0);
		expect(getImageData).toHaveBeenCalledWith(0, 0, 64, 64);
		expect(bitmap.close).toHaveBeenCalledTimes(1);
	});

	it("closes the bitmap and returns null when the 2d context is missing", async () => {
		const bitmap = mockBitmap(64, 64);
		vi.stubGlobal("createImageBitmap", vi.fn().mockResolvedValue(bitmap));
		vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);

		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toBeNull();
		expect(bitmap.close).toHaveBeenCalledTimes(1);
	});

	it("returns null and still closes the bitmap when decoding fails", async () => {
		vi.stubGlobal(
			"createImageBitmap",
			vi.fn().mockRejectedValue(new Error("decode failed")),
		);
		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "broken.png")),
		).resolves.toBeNull();

		const bitmap = mockBitmap(64, 64);
		vi.stubGlobal("createImageBitmap", vi.fn().mockResolvedValue(bitmap));
		vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
			drawImage: () => {
				throw new Error("draw failed");
			},
			getImageData: vi.fn(),
		} as unknown as CanvasRenderingContext2D);

		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toBeNull();
		expect(bitmap.close).toHaveBeenCalledTimes(1);
	});

	it("returns null when reading canvas pixels throws", async () => {
		const bitmap = mockBitmap(64, 64);
		vi.stubGlobal("createImageBitmap", vi.fn().mockResolvedValue(bitmap));
		vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
			drawImage: vi.fn(),
			getImageData: () => {
				throw new Error("tainted canvas");
			},
		} as unknown as CanvasRenderingContext2D);

		await expect(
			detectMinecraftTextureFromFile(new File(["png"], "skin.png")),
		).resolves.toBeNull();
		expect(bitmap.close).toHaveBeenCalledTimes(1);
	});
});

describe("detectTextureTypeFromPixels boundaries", () => {
	it("ignores pixels at or below the alpha painted threshold", () => {
		const transparent = blankPixels(64, 32);
		paintRect(transparent, 8, 24, 2, 2, 16);
		expect(detectTextureTypeFromPixels(transparent)).toBeNull();

		const painted = blankPixels(64, 32);
		paintRect(painted, 8, 24, 2, 2, 17);
		expect(detectTextureTypeFromPixels(painted)).toBe("skin");
	});

	it("classifies 64x32 canvases painted only in the cape rows as capes", () => {
		const cape = blankPixels(64, 32);
		paintRect(cape, 0, 17, 1, 5);
		expect(detectTextureTypeFromPixels(cape)).toBe("cape");
	});

	it.each([
		[22, 16],
		[21, 17],
		[24, 18],
		[64, 16],
		[128, 32],
		[96, 96],
		[63, 32],
	])("returns null for unsupported size %ix%i", (width, height) => {
		expect(detectTextureTypeFromPixels(blankPixels(width, height))).toBeNull();
	});

	it("classifies blank cape-only multiples as capes", () => {
		expect(detectTextureTypeFromPixels(blankPixels(22, 17))).toBe("cape");
		expect(detectTextureTypeFromPixels(blankPixels(44, 34))).toBe("cape");
	});
});
