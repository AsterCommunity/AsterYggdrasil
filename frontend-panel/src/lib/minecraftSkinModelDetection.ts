import type { MinecraftTextureModel, MinecraftTextureType } from "@/types/api";

type SkinPixels = {
	height: number;
	data: Uint8ClampedArray | Uint8Array;
	width: number;
};

const ALPHA_CLEAR_THRESHOLD = 16;
const ALPHA_PAINTED_THRESHOLD = 16;
const SLIM_BASE_SIZE = 64;

/**
 * Heuristic slim/classic detection from a Minecraft skin texture.
 *
 * Slim (3px arms) skins leave the outer columns of both arm back faces
 * transparent: right arm back face covers x=51..53 instead of 52..55, left
 * arm back face covers x=43..45 instead of 44..47. We require those outer
 * columns to be clear on both arms and at least one painted front-arm pixel
 * as a sanity check. Legacy 64x32 textures and non-square textures are
 * always classic; square multiples of 64x64 are sampled at their scale.
 */
export function detectSkinModelFromPixels(
	pixels: SkinPixels,
): MinecraftTextureModel {
	const { width, height, data } = pixels;
	if (
		width !== height ||
		width < SLIM_BASE_SIZE ||
		width % SLIM_BASE_SIZE !== 0
	) {
		return "default";
	}
	const scale = width / SLIM_BASE_SIZE;
	const alphaAt = (x: number, y: number) => {
		const scaledX = Math.min(width - 1, x * scale);
		const scaledY = Math.min(height - 1, y * scale);
		return data[(scaledY * width + scaledX) * 4 + 3] ?? 0;
	};
	const columnClear = (x: number, ys: readonly number[]) =>
		ys.every((y) => alphaAt(x, y) <= ALPHA_CLEAR_THRESHOLD);

	const rightBackClear =
		columnClear(54, [20, 23, 26, 29, 31]) && columnClear(55, [20, 31]);
	const leftBackClear =
		columnClear(46, [52, 55, 58, 61, 63]) && columnClear(47, [52, 63]);
	const rightArmPainted =
		alphaAt(45, 20) > ALPHA_PAINTED_THRESHOLD ||
		alphaAt(45, 31) > ALPHA_PAINTED_THRESHOLD;
	const leftArmPainted =
		alphaAt(37, 52) > ALPHA_PAINTED_THRESHOLD ||
		alphaAt(37, 63) > ALPHA_PAINTED_THRESHOLD;

	if (rightBackClear && leftBackClear && rightArmPainted && leftArmPainted) {
		return "slim";
	}
	return "default";
}

/**
 * Reads the uploaded PNG pixels and infers the skin arm model. Returns null
 * when detection is not applicable (non-skin uploads, non-browser runtimes
 * or undecodable images) so callers keep the current selection.
 */
export async function detectSkinModelFromFile(
	file: File,
	textureType: MinecraftTextureType,
): Promise<MinecraftTextureModel | null> {
	if (textureType !== "skin") return null;
	if (
		typeof document === "undefined" ||
		typeof createImageBitmap !== "function"
	) {
		return null;
	}
	try {
		const bitmap = await createImageBitmap(file);
		try {
			if (bitmap.width !== bitmap.height) return "default";
			const canvas = document.createElement("canvas");
			canvas.width = bitmap.width;
			canvas.height = bitmap.height;
			const context = canvas.getContext("2d", { willReadFrequently: true });
			if (!context) return null;
			context.drawImage(bitmap, 0, 0);
			const imageData = context.getImageData(0, 0, bitmap.width, bitmap.height);
			return detectSkinModelFromPixels({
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
