import { describe, expect, it } from "vitest";
import {
	detectMinecraftTextureFromPixels,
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
) {
	for (let y = y0; y < y0 + h; y += 1) {
		for (let x = x0; x < x0 + w; x += 1) {
			pixels.data[(y * pixels.width + x) * 4 + 3] = 255;
		}
	}
}

describe("detectTextureTypeFromPixels", () => {
	it("classifies square 64x64 multiples as skins", () => {
		expect(detectTextureTypeFromPixels(blankPixels(64, 64))).toBe("skin");
		expect(detectTextureTypeFromPixels(blankPixels(128, 128))).toBe("skin");
	});

	it("classifies native 22x17 cape canvases as capes", () => {
		const cape = blankPixels(22, 17);
		paintRect(cape, 1, 1, 10, 16);
		expect(detectTextureTypeFromPixels(cape)).toBe("cape");

		const scaled = blankPixels(44, 34);
		paintRect(scaled, 2, 2, 20, 32);
		expect(detectTextureTypeFromPixels(scaled)).toBe("cape");
	});

	it("separates a 64x32 cape from a legacy skin by painted region", () => {
		const cape = blankPixels(64, 32);
		paintRect(cape, 0, 0, 22, 17);
		expect(detectTextureTypeFromPixels(cape)).toBe("cape");

		const legacySkin = blankPixels(64, 32);
		paintRect(legacySkin, 0, 0, 64, 32);
		expect(detectTextureTypeFromPixels(legacySkin)).toBe("skin");

		const wideCape = blankPixels(64, 32);
		paintRect(wideCape, 22, 0, 13, 17);
		expect(detectTextureTypeFromPixels(wideCape)).toBe("cape");

		const capeWithDecorationBelow = blankPixels(64, 32);
		paintRect(capeWithDecorationBelow, 0, 0, 22, 17);
		paintRect(capeWithDecorationBelow, 22, 17, 1, 5);
		paintRect(capeWithDecorationBelow, 35, 0, 10, 22);
		expect(detectTextureTypeFromPixels(capeWithDecorationBelow)).toBe("cape");

		const legacySkinBody = blankPixels(64, 32);
		paintRect(legacySkinBody, 16, 22, 8, 10);
		expect(detectTextureTypeFromPixels(legacySkinBody)).toBe("skin");
	});

	it("samples scaled 64x32 canvases at their scale", () => {
		const cape = blankPixels(128, 64);
		paintRect(cape, 0, 0, 44, 34);
		expect(detectTextureTypeFromPixels(cape)).toBe("cape");

		const skin = blankPixels(128, 64);
		paintRect(skin, 0, 0, 44, 34);
		paintRect(skin, 32, 44, 16, 20);
		expect(detectTextureTypeFromPixels(skin)).toBe("skin");

		const scaledCapeWithDecoration = blankPixels(1024, 512);
		paintRect(scaledCapeWithDecoration, 0, 0, 352, 272);
		paintRect(scaledCapeWithDecoration, 560, 0, 176, 352);
		expect(detectTextureTypeFromPixels(scaledCapeWithDecoration)).toBe("cape");
	});

	it("returns null for blank or unsupported canvases", () => {
		expect(detectTextureTypeFromPixels(blankPixels(64, 32))).toBeNull();
		expect(detectTextureTypeFromPixels(blankPixels(63, 64))).toBeNull();
	});
});

describe("detectMinecraftTextureFromPixels", () => {
	it("returns the skin model alongside a skin type", () => {
		const slim = blankPixels(64, 64);
		paintRect(slim, 51, 20, 3, 12);
		paintRect(slim, 43, 52, 3, 12);
		paintRect(slim, 44, 20, 3, 12);
		paintRect(slim, 36, 52, 3, 12);
		expect(detectMinecraftTextureFromPixels(slim)).toEqual({
			model: "slim",
			textureType: "skin",
		});
	});

	it("leaves the model unset for capes", () => {
		const cape = blankPixels(64, 32);
		paintRect(cape, 0, 0, 22, 17);
		expect(detectMinecraftTextureFromPixels(cape)).toEqual({
			model: null,
			textureType: "cape",
		});
	});
});
