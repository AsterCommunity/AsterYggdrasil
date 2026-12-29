import type { MinecraftTextureModel, MinecraftTextureType } from "@/types/api";
import { detectSkinModelFromPixels } from "./minecraftSkinModelDetection";

export type TexturePixels = {
	height: number;
	data: Uint8ClampedArray | Uint8Array;
	width: number;
};

export type DetectedMinecraftTexture = {
	textureType: MinecraftTextureType;
	/** The arm model for skins; null for capes. */
	model: MinecraftTextureModel | null;
};

const ALPHA_PAINTED_THRESHOLD = 16;
const CAPE_UNIT_WIDTH = 22;
const CAPE_UNIT_HEIGHT = 17;
const SKIN_UNIT_WIDTH = 64;
const SKIN_UNIT_HEIGHT = 32;
const SKIN_SQUARE_UNIT = 64;
/**
 * Legacy skins paint their body and limb faces through rows 20–31; capes
 * only require the top-left 22×17 region and editors sometimes leave
 * decorative pixels just below it (rows 17–21). Treat paint in rows 22+
 * as the skin body signal so those cape canvases stay capes.
 */
const SKIN_BODY_EVIDENCE_UNIT_Y = 22;

/**
 * Infers whether a Minecraft texture is a skin or a cape.
 *
 * Square 64x64 multiples are skin-only. Legacy cape canvases (22x17
 * multiples) are cape-only. A 64x32 canvas is valid for both a legacy skin
 * and a cape; capes keep their painted pixels within the top 17 rows of the
 * canvas (their horizontal extent varies by design), while legacy skins
 * paint the body and limb rows below them. Returns null for blank or
 * unrecognizable textures so callers keep the current selection.
 */
export function detectTextureTypeFromPixels(
	pixels: TexturePixels,
): MinecraftTextureType | null {
	const { width, height, data } = pixels;
	if (
		isMultipleTextureSize(width, height, SKIN_SQUARE_UNIT, SKIN_SQUARE_UNIT)
	) {
		return "skin";
	}
	const capeNative = isMultipleTextureSize(
		width,
		height,
		CAPE_UNIT_WIDTH,
		CAPE_UNIT_HEIGHT,
	);
	const skinCanvas = isMultipleTextureSize(
		width,
		height,
		SKIN_UNIT_WIDTH,
		SKIN_UNIT_HEIGHT,
	);
	if (capeNative && !skinCanvas) return "cape";
	if (!skinCanvas) return null;

	const scale = width / SKIN_UNIT_WIDTH;
	const skinBodyTop = SKIN_BODY_EVIDENCE_UNIT_Y * scale;
	let hasPaintedPixel = false;
	for (let y = 0; y < height; y += 1) {
		for (let x = 0; x < width; x += 1) {
			const alpha = data[(y * width + x) * 4 + 3] ?? 0;
			if (alpha <= ALPHA_PAINTED_THRESHOLD) continue;
			hasPaintedPixel = true;
			if (y >= skinBodyTop) return "skin";
		}
	}
	return hasPaintedPixel ? "cape" : null;
}

/**
 * Infers the texture type and, for skins, the arm model from decoded pixels.
 * Returns null when nothing painted lets the type be inferred.
 */
export function detectMinecraftTextureFromPixels(
	pixels: TexturePixels,
): DetectedMinecraftTexture | null {
	const textureType = detectTextureTypeFromPixels(pixels);
	if (!textureType) return null;
	return {
		textureType,
		model: textureType === "skin" ? detectSkinModelFromPixels(pixels) : null,
	};
}

/**
 * Reads the uploaded PNG pixels and infers its texture type and skin model.
 * Returns null when detection is not applicable (non-browser runtimes,
 * undecodable images, or blank textures) so callers keep the current
 * selection.
 */
export async function detectMinecraftTextureFromFile(
	file: File,
): Promise<DetectedMinecraftTexture | null> {
	if (
		typeof document === "undefined" ||
		typeof createImageBitmap !== "function"
	) {
		return null;
	}
	try {
		const bitmap = await createImageBitmap(file);
		try {
			const canvas = document.createElement("canvas");
			canvas.width = bitmap.width;
			canvas.height = bitmap.height;
			const context = canvas.getContext("2d", { willReadFrequently: true });
			if (!context) return null;
			context.drawImage(bitmap, 0, 0);
			const imageData = context.getImageData(0, 0, bitmap.width, bitmap.height);
			return detectMinecraftTextureFromPixels({
				data: imageData.data,
				height: imageData.height,
				width: imageData.width,
			});
		} finally {
			bitmap.close();
		}
	} catch {
		return null;
	}
}

function isMultipleTextureSize(
	width: number,
	height: number,
	unitWidth: number,
	unitHeight: number,
) {
	return (
		width >= unitWidth &&
		height >= unitHeight &&
		width % unitWidth === 0 &&
		height % unitHeight === 0 &&
		width / unitWidth === height / unitHeight
	);
}
