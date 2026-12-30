import { describe, expect, it } from "vitest";
import { formatTextureKind } from "./textureKind";

function createT(key: string) {
	return ((translationKey: string) =>
		`${key}:${translationKey}`) as unknown as Parameters<
		typeof formatTextureKind
	>[1];
}

describe("formatTextureKind", () => {
	it("formats skins with their model", () => {
		const t = createT("t");
		expect(
			formatTextureKind({ texture_model: "slim", texture_type: "skin" }, t),
		).toBe("t:wardrobe.type.skin / t:profiles.slimModel");
		expect(
			formatTextureKind({ texture_model: "default", texture_type: "skin" }, t),
		).toBe("t:wardrobe.type.skin / t:profiles.defaultModel");
		expect(
			formatTextureKind({ texture_model: null, texture_type: "skin" }, t),
		).toBe("t:wardrobe.type.skin / t:profiles.defaultModel");
	});

	it("formats non-skin textures by type", () => {
		const t = createT("t");
		expect(
			formatTextureKind({ texture_model: "slim", texture_type: "cape" }, t),
		).toBe("t:wardrobe.type.cape");
	});
});
