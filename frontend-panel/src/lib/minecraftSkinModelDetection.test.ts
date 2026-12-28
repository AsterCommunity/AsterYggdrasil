import { describe, expect, it } from "vitest";
import { detectSkinModelFromPixels } from "./minecraftSkinModelDetection";

function blankPixels(size = 64) {
	return {
		data: new Uint8ClampedArray(size * size * 4),
		height: size,
		width: size,
	};
}

function paintRect(
	pixels: ReturnType<typeof blankPixels>,
	x0: number,
	y0: number,
	w: number,
	h: number,
) {
	for (let y = y0; y < y0 + h; y += 1) {
		for (let x = x0; x < x0 + w; x += 1) {
			pixels.data[(y * pixels.width + x) * 4 + 3] = 255;
		}
	}
}

describe("detectSkinModelFromPixels", () => {
	it("detects a classic 4px-arm skin", () => {
		const pixels = blankPixels();
		// Right arm back face x=52..55 and left arm back face x=44..47.
		paintRect(pixels, 52, 20, 4, 12);
		paintRect(pixels, 44, 52, 4, 12);
		paintRect(pixels, 44, 20, 4, 12);
		paintRect(pixels, 36, 52, 4, 12);

		expect(detectSkinModelFromPixels(pixels)).toBe("default");
	});

	it("detects a slim 3px-arm skin whose outer back-face columns are empty", () => {
		const pixels = blankPixels();
		// Slim back faces stop before the outer columns of each arm cell.
		paintRect(pixels, 51, 20, 3, 12);
		paintRect(pixels, 43, 52, 3, 12);
		paintRect(pixels, 44, 20, 3, 12);
		paintRect(pixels, 36, 52, 3, 12);

		expect(detectSkinModelFromPixels(pixels)).toBe("slim");
	});

	it("treats legacy 64x32 and fully transparent arm textures as classic", () => {
		const legacy = {
			data: new Uint8ClampedArray(64 * 32 * 4),
			height: 32,
			width: 64,
		};
		expect(detectSkinModelFromPixels(legacy)).toBe("default");
		expect(detectSkinModelFromPixels(blankPixels())).toBe("default");
	});

	it("samples scaled 128x128 skins at their scale", () => {
		const pixels = blankPixels(128);
		paintRect(pixels, 102, 40, 6, 24);
		paintRect(pixels, 86, 104, 6, 24);
		paintRect(pixels, 88, 40, 6, 24);
		paintRect(pixels, 72, 104, 6, 24);

		expect(detectSkinModelFromPixels(pixels)).toBe("slim");
	});
});
