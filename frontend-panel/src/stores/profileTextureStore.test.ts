import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MinecraftTextureMetadata } from "@/types/api";
import { profileTextureStore } from "./profileTextureStore";

function texture(
	id: number,
	textureType: "skin" | "cape",
	source: "bound" | "default" | "wardrobe",
): MinecraftTextureMetadata {
	return {
		id,
		texture_type: textureType,
		source,
		url: `https://textures.example/${id}.png`,
	} as MinecraftTextureMetadata;
}

function loaderReturning(textures: MinecraftTextureMetadata[]) {
	return vi.fn().mockResolvedValue(textures);
}

describe("profileTextureStore", () => {
	beforeEach(() => {
		profileTextureStore.clearProfileTextures();
	});

	it("deduplicates concurrent lookups for the same uuid", async () => {
		const loader = loaderReturning([texture(1, "skin", "bound")]);

		const [first, second] = await Promise.all([
			profileTextureStore.getProfileTextures("uuid-1", loader),
			profileTextureStore.getProfileTextures("uuid-1", loader),
		]);

		expect(loader).toHaveBeenCalledTimes(1);
		expect(first).toBe(second);
	});

	it("serves the cached promise within the ttl and forces past mutations", async () => {
		const cachedLoader = loaderReturning([texture(1, "skin", "bound")]);
		const freshLoader = loaderReturning([texture(2, "skin", "bound")]);

		await profileTextureStore.getProfileTextures("uuid-1", cachedLoader);
		await profileTextureStore.getProfileTextures("uuid-1", cachedLoader);
		expect(cachedLoader).toHaveBeenCalledTimes(1);

		const forced = await profileTextureStore.getProfileTextures(
			"uuid-1",
			freshLoader,
			{ force: true },
		);
		expect(freshLoader).toHaveBeenCalledTimes(1);
		expect(forced[0].id).toBe(2);
	});

	it("caches per uuid independently", async () => {
		const loaderA = loaderReturning([texture(1, "skin", "bound")]);
		const loaderB = loaderReturning([texture(2, "cape", "bound")]);

		await profileTextureStore.getProfileTextures("uuid-a", loaderA);
		await profileTextureStore.getProfileTextures("uuid-b", loaderB);

		expect(loaderA).toHaveBeenCalledTimes(1);
		expect(loaderB).toHaveBeenCalledTimes(1);
	});

	it("invalidates a single uuid after wardrobe-side mutations", async () => {
		const cachedLoader = loaderReturning([texture(1, "skin", "bound")]);
		const freshLoader = loaderReturning([texture(2, "skin", "bound")]);

		await profileTextureStore.getProfileTextures("uuid-1", cachedLoader);
		profileTextureStore.invalidateProfileTextures("uuid-1");
		await profileTextureStore.getProfileTextures("uuid-1", freshLoader);

		expect(freshLoader).toHaveBeenCalledTimes(1);
	});

	it("extracts only the bound skin url for avatars", async () => {
		const loader = loaderReturning([
			texture(1, "cape", "bound"),
			texture(2, "skin", "wardrobe"),
			texture(3, "skin", "bound"),
		]);

		const url = await profileTextureStore.getProfileSkinTextureUrl(
			"uuid-1",
			loader,
		);

		expect(url).toBe("https://textures.example/3.png");
		expect(
			await profileTextureStore.getProfileSkinTextureUrl("uuid-1", loader),
		).toBe(url);
		expect(loader).toHaveBeenCalledTimes(1);
	});

	it("falls back to the default skin url when no bound skin exists", async () => {
		const loader = loaderReturning([
			texture(1, "skin", "wardrobe"),
			texture(2, "skin", "default"),
		]);

		expect(
			await profileTextureStore.getProfileSkinTextureUrl("uuid-1", loader),
		).toBe("https://textures.example/2.png");
	});

	it("returns null when neither a bound nor a default skin exists", async () => {
		const loader = loaderReturning([texture(1, "skin", "wardrobe")]);

		expect(
			await profileTextureStore.getProfileSkinTextureUrl("uuid-1", loader),
		).toBeNull();
	});
});
