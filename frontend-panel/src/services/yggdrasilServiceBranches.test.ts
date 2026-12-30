import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMock = vi.hoisted(() => ({
	deleteRequest: vi.fn(),
	get: vi.fn(),
	patch: vi.fn(),
	post: vi.fn(),
	put: vi.fn(),
	rootClientGet: vi.fn(),
	rootClientRequest: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		api: {
			delete: apiMock.deleteRequest,
			get: apiMock.get,
			patch: apiMock.patch,
			post: apiMock.post,
			put: apiMock.put,
			rootClient: {
				get: apiMock.rootClientGet,
				request: apiMock.rootClientRequest,
			},
		},
	};
});

beforeEach(() => {
	apiMock.deleteRequest.mockReset();
	apiMock.get.mockReset();
	apiMock.patch.mockReset();
	apiMock.post.mockReset();
	apiMock.put.mockReset();
	apiMock.rootClientGet.mockReset();
	apiMock.rootClientRequest.mockReset();
	vi.resetModules();
});

async function loadService() {
	return await import("./yggdrasilService");
}

function decodePrefetched(value: string) {
	const bytes = Uint8Array.from(atob(value), (char) => char.charCodeAt(0));
	return JSON.parse(new TextDecoder().decode(bytes));
}

const emptyPage = { items: [], limit: 20, next_cursor: null, total: 0 };

describe("yggdrasil protocol helpers", () => {
	it("derives the default API root from the current origin", async () => {
		const { yggdrasilApiRoot } = await loadService();
		const origin = window.location.origin;

		expect(yggdrasilApiRoot()).toBe(`${origin}/api/yggdrasil`);
		expect(yggdrasilApiRoot(null)).toBe(`${origin}/api/yggdrasil`);
		expect(yggdrasilApiRoot({ public_base_urls: [] })).toBe(
			`${origin}/api/yggdrasil`,
		);
		expect(yggdrasilApiRoot({ public_base_urls: ["   ", ""] })).toBe(
			`${origin}/api/yggdrasil`,
		);
	});

	it("uses the first non-blank configured public base URL after trimming", async () => {
		const { yggdrasilApiRoot } = await loadService();

		expect(
			yggdrasilApiRoot({
				public_base_urls: [
					"   ",
					"  https://skin.example.test/api/yggdrasil  ",
					"https://ignored.example.test/api/yggdrasil",
				],
			}),
		).toBe("https://skin.example.test/api/yggdrasil");
		expect(yggdrasilApiRoot({ public_base_urls: ["/custom/yggdrasil"] })).toBe(
			`${window.location.origin}/custom/yggdrasil`,
		);
	});

	it("builds the authlib-injector add-server URI with an encoded API root", async () => {
		const { yggdrasilAddServerUri } = await loadService();

		expect(
			yggdrasilAddServerUri("https://skin.example.test/api/yggdrasil"),
		).toBe(
			"authlib-injector:yggdrasil-server:https%3A%2F%2Fskin.example.test%2Fapi%2Fyggdrasil",
		);
		expect(yggdrasilAddServerUri()).toBe(
			`authlib-injector:yggdrasil-server:${encodeURIComponent(
				`${window.location.origin}/api/yggdrasil`,
			)}`,
		);
	});

	it("base64-encodes UTF-8 metadata JSON for prefetched injection", async () => {
		const { yggdrasilPrefetchedMetadata } = await loadService();
		const metadata = {
			meta: {
				feature: { non_email_login: true },
				implementationName: "AsterYggdrasil",
				implementationVersion: "1.0.0",
				serverName: "皮肤站 ✨",
			},
			signaturePublickey: "public-key",
			skinDomains: ["textures.example"],
		};

		const encoded = yggdrasilPrefetchedMetadata(metadata);

		expect(decodePrefetched(encoded)).toEqual(metadata);
	});

	it("exposes status, error code and cause on protocol errors", async () => {
		const { YggdrasilProtocolError } = await loadService();

		const withCause = new YggdrasilProtocolError(403, {
			cause: "texture",
			error: "ForbiddenOperationException",
			errorMessage: "Invalid token",
		});
		const withoutCause = new YggdrasilProtocolError(400, {
			error: "IllegalArgumentException",
			errorMessage: "Bad request",
		});

		expect(withCause).toBeInstanceOf(Error);
		expect(withCause.name).toBe("YggdrasilProtocolError");
		expect(withCause.message).toBe("Invalid token");
		expect(withCause.status).toBe(403);
		expect(withCause.error).toBe("ForbiddenOperationException");
		expect(withCause.cause).toBe("texture");
		expect(withoutCause.cause).toBeUndefined();
		expect(withoutCause.status).toBe(400);
	});
});

describe("yggdrasil service reads", () => {
	it("forwards the abort signal to protocol metadata", async () => {
		const signal = new AbortController().signal;
		const metadata = {
			meta: {
				feature: { non_email_login: true },
				implementationName: "AsterYggdrasil",
				implementationVersion: "1.0.0",
				serverName: "Aster",
			},
			signaturePublickey: "public-key",
			skinDomains: [],
		};
		apiMock.rootClientGet.mockResolvedValue({ data: metadata });
		const { yggdrasilService } = await loadService();

		await expect(yggdrasilService.metadata(signal)).resolves.toEqual(metadata);
		expect(apiMock.rootClientGet).toHaveBeenCalledWith("/api/yggdrasil", {
			signal,
		});
	});

	it("lists profiles with the full query and unwraps page items", async () => {
		const profile = {
			created_at: "2026-06-15T00:00:00Z",
			id: 7,
			name: "Steve",
			texture_model: "default",
			updated_at: "2026-06-15T00:00:00Z",
			uploadable_textures: "skin,cape",
			user_id: 1,
			uuid: "profile-uuid",
		};
		const page = { items: [profile], limit: 5, next_cursor: null, total: 1 };
		apiMock.get.mockResolvedValueOnce(page).mockResolvedValueOnce(page);
		const { yggdrasilService } = await loadService();

		const signal = new AbortController().signal;
		await yggdrasilService.listProfiles(
			{ after_id: 7, limit: 5, query: "steve" },
			signal,
		);
		await expect(
			yggdrasilService.listProfileItems({ query: "steve" }),
		).resolves.toEqual([profile]);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/me/minecraft-profiles?limit=5&after_id=7&query=steve",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/me/minecraft-profiles?query=steve",
			{ signal: undefined },
		);
	});

	it("creates profiles and reads profile textures with optional signal", async () => {
		const signal = new AbortController().signal;
		apiMock.post.mockResolvedValue({ uuid: "profile-uuid" });
		apiMock.get.mockResolvedValue([]);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.createProfile({ name: "Steve" });
		await yggdrasilService.listProfileTextures("profile-uuid");
		await yggdrasilService.listProfileTextures("profile-uuid", signal);

		expect(apiMock.post).toHaveBeenCalledWith("/me/minecraft-profiles", {
			name: "Steve",
		});
		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/me/minecraft-profiles/profile-uuid/textures",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/me/minecraft-profiles/profile-uuid/textures",
			{ signal },
		);
	});

	it("lists wardrobe textures with all filters and unwraps items", async () => {
		const signal = new AbortController().signal;
		const page = { items: [{ id: 9 }], limit: 10, next_cursor: null, total: 1 };
		apiMock.get.mockResolvedValueOnce(page).mockResolvedValueOnce(page);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.listWardrobeTextures(
			{
				after_id: 8,
				after_rank: 2.25,
				after_updated_at: "2026-06-15T00:00:00Z",
				keyword: "Blue",
				limit: 10,
				q: "jacket",
				tag_ids: [3, 4],
				tag_search_method: "all",
				texture_type: "skin",
			},
			signal,
		);
		await expect(
			yggdrasilService.listWardrobeTextureItems({ limit: 10 }),
		).resolves.toEqual([{ id: 9 }]);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/me/wardrobe/textures?limit=10&after_updated_at=2026-06-15T00%3A00%3A00Z&after_id=8&after_rank=2.25&q=jacket&keyword=Blue&texture_type=skin&tag_ids=3%2C4&tag_search_method=all",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/me/wardrobe/textures?limit=10",
			{ signal: undefined },
		);
	});

	it("defaults wardrobe tag page size and normalizes blank keywords", async () => {
		apiMock.get.mockResolvedValue(emptyPage);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.listTextureLibraryTagsPage();
		await yggdrasilService.listTextureLibraryTagsPage({
			keyword: "   ",
			limit: 12,
		});
		await yggdrasilService.listTextureLibraryTagsPage({
			after_id: 0,
			after_name: "",
			after_sort_order: 0,
			keyword: "  Featured  ",
		});

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/me/wardrobe/tags?limit=30",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/me/wardrobe/tags?limit=12",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/me/wardrobe/tags?limit=30&keyword=Featured&after_sort_order=0&after_id=0",
		);
	});

	it("forwards signals to wardrobe tag pages", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue(emptyPage);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.listTextureLibraryTagsPage({ keyword: "x" }, signal);
		await yggdrasilService.listPublicTextureLibraryTags(
			{ keyword: "x" },
			signal,
		);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/me/wardrobe/tags?limit=30&keyword=x",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/pub/texture-library/tags?limit=30&keyword=x",
			{ signal },
		);
	});

	it("defaults public tag page size and normalizes keywords", async () => {
		apiMock.get.mockResolvedValue(emptyPage);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.listPublicTextureLibraryTags();
		await yggdrasilService.listPublicTextureLibraryTags({
			after_id: 4,
			after_name: "Classic",
			after_sort_order: 10,
			keyword: "  Soft  ",
			limit: 7,
		});

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/pub/texture-library/tags?limit=30",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/pub/texture-library/tags?limit=7&keyword=Soft&after_sort_order=10&after_name=Classic&after_id=4",
		);
	});

	it("lists public library textures with rank cursor and optional signal", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue(emptyPage);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.listPublicTextureLibraryTextures({
			after_id: 31,
			after_rank: 0.5,
			after_updated_at: "2026-06-15T00:00:00Z",
			keyword: "Shared",
			limit: 12,
			q: "skin+blue",
			tag_ids: [3],
			tag_search_method: "any",
			texture_type: "skin",
		});
		await yggdrasilService.listPublicTextureLibraryTextures(
			{ limit: 5 },
			signal,
		);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/pub/texture-library/textures?limit=12&after_updated_at=2026-06-15T00%3A00%3A00Z&after_id=31&after_rank=0.5&q=skin%2Bblue&keyword=Shared&texture_type=skin&tag_ids=3&tag_search_method=any",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/pub/texture-library/textures?limit=5",
			{ signal },
		);
	});

	it("reads a public texture with and without signal", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue({ id: 12 });
		const { yggdrasilService } = await loadService();

		await yggdrasilService.getPublicTextureLibraryTexture(12);
		await yggdrasilService.getPublicTextureLibraryTexture(12, signal);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/pub/texture-library/textures/12",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/pub/texture-library/textures/12",
			{ signal },
		);
	});

	it("reads a profile by uuid with unsigned defaults and signal forwarding", async () => {
		const signal = new AbortController().signal;
		apiMock.rootClientGet.mockResolvedValue({
			data: { id: "profile-uuid", name: "Steve" },
		});
		const { yggdrasilService } = await loadService();

		await expect(
			yggdrasilService.profileByUuid("profile-uuid"),
		).resolves.toEqual({
			id: "profile-uuid",
			name: "Steve",
		});
		await yggdrasilService.profileByUuid("profile-uuid", true, signal);

		expect(apiMock.rootClientGet).toHaveBeenNthCalledWith(
			1,
			"/api/yggdrasil/sessionserver/session/minecraft/profile/profile-uuid?unsigned=false",
			{ signal: undefined },
		);
		expect(apiMock.rootClientGet).toHaveBeenNthCalledWith(
			2,
			"/api/yggdrasil/sessionserver/session/minecraft/profile/profile-uuid?unsigned=true",
			{ signal },
		);
	});
});

describe("yggdrasil service mutations", () => {
	it("copies public textures with default and explicit requests", async () => {
		apiMock.post.mockResolvedValue({ id: 9 });
		const { yggdrasilService } = await loadService();

		await yggdrasilService.copyPublicTextureToWardrobe(12);
		await yggdrasilService.copyPublicTextureToWardrobe(12, {
			display_name: "Copy",
		});

		expect(apiMock.post).toHaveBeenNthCalledWith(
			1,
			"/me/wardrobe/textures/12/copy",
			{},
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			2,
			"/me/wardrobe/textures/12/copy",
			{ display_name: "Copy" },
		);
	});

	it("uploads wardrobe textures with default model values and cape omission", async () => {
		const skinFile = new File(["skin"], "skin.png", { type: "image/png" });
		const capeFile = new File(["cape"], "cape.png", { type: "image/png" });
		apiMock.post.mockResolvedValue({ id: 9 });
		const { yggdrasilService } = await loadService();

		await yggdrasilService.uploadWardrobeTexture({
			file: skinFile,
			textureType: "skin",
		});
		await yggdrasilService.uploadWardrobeTexture({
			file: skinFile,
			model: "default",
			textureType: "skin",
		});
		await yggdrasilService.uploadWardrobeTexture({
			file: capeFile,
			model: "slim",
			name: "  Hero Cape  ",
			textureType: "cape",
		});

		expect(apiMock.post).toHaveBeenNthCalledWith(
			1,
			"/me/wardrobe/textures/skin",
			expect.any(FormData),
		);
		const defaultModelForm = apiMock.post.mock.calls[0]?.[1] as FormData;
		expect(defaultModelForm.has("model")).toBe(true);
		expect(defaultModelForm.get("model")).toBe("");
		expect(defaultModelForm.has("name")).toBe(false);
		expect(defaultModelForm.get("file")).toBe(skinFile);

		const explicitDefaultForm = apiMock.post.mock.calls[1]?.[1] as FormData;
		expect(explicitDefaultForm.has("model")).toBe(true);
		expect(explicitDefaultForm.get("model")).toBe("");

		expect(apiMock.post).toHaveBeenNthCalledWith(
			3,
			"/me/wardrobe/textures/cape",
			expect.any(FormData),
		);
		const capeForm = apiMock.post.mock.calls[2]?.[1] as FormData;
		expect(capeForm.has("model")).toBe(false);
		expect(capeForm.get("name")).toBe("Hero Cape");
		expect(capeForm.get("file")).toBe(capeFile);
	});

	it("binds and unbinds profile textures", async () => {
		apiMock.put.mockResolvedValue({ id: 9 });
		apiMock.deleteRequest.mockResolvedValue(undefined);
		const { yggdrasilService } = await loadService();

		await yggdrasilService.bindProfileTexture({
			textureId: 9,
			textureType: "skin",
			uuid: "profile-uuid",
		});
		await yggdrasilService.unbindProfileTexture({
			textureType: "cape",
			uuid: "profile-uuid",
		});

		expect(apiMock.put).toHaveBeenCalledWith(
			"/me/minecraft-profiles/profile-uuid/textures/skin",
			{ texture_id: 9 },
		);
		expect(apiMock.deleteRequest).toHaveBeenCalledWith(
			"/me/minecraft-profiles/profile-uuid/textures/cape",
		);
	});

	it("uploads protocol textures for skins and capes with bearer auth", async () => {
		const file = new File(["png"], "cape.png", { type: "image/png" });
		apiMock.rootClientRequest.mockResolvedValue({ status: 204 });
		const { yggdrasilService } = await loadService();

		await yggdrasilService.uploadTexture({
			accessToken: "token-1",
			file,
			textureType: "skin",
			uuid: "profile-uuid",
		});
		await yggdrasilService.uploadTexture({
			accessToken: "token-2",
			file,
			model: "slim",
			textureType: "cape",
			uuid: "profile-uuid",
		});

		expect(apiMock.rootClientRequest).toHaveBeenNthCalledWith(
			1,
			expect.objectContaining({
				headers: { Authorization: "Bearer token-1" },
				method: "put",
				url: "/api/yggdrasil/api/user/profile/profile-uuid/skin",
			}),
		);
		const skinRequest = apiMock.rootClientRequest.mock.calls[0]?.[0] as {
			data: FormData;
		};
		expect(skinRequest.data.get("model")).toBe("");
		expect(skinRequest.data.get("file")).toBe(file);

		const capeRequest = apiMock.rootClientRequest.mock.calls[1]?.[0] as {
			data: FormData;
			headers: Record<string, string>;
		};
		expect(capeRequest.headers.Authorization).toBe("Bearer token-2");
		expect(capeRequest.data.has("model")).toBe(false);
		expect(capeRequest.data.get("file")).toBe(file);
	});

	it("deletes protocol textures without a request body", async () => {
		apiMock.rootClientRequest.mockResolvedValue({ status: 204 });
		const { yggdrasilService } = await loadService();

		await expect(
			yggdrasilService.deleteTexture({
				accessToken: "token-1",
				textureType: "cape",
				uuid: "profile-uuid",
			}),
		).resolves.toBeUndefined();

		expect(apiMock.rootClientRequest).toHaveBeenCalledWith({
			data: undefined,
			headers: { Authorization: "Bearer token-1" },
			method: "delete",
			url: "/api/yggdrasil/api/user/profile/profile-uuid/cape",
		});
	});

	it("maps protocol error bodies on uploads and converts string statuses", async () => {
		apiMock.rootClientRequest.mockRejectedValue({
			response: {
				data: {
					error: "ForbiddenOperationException",
					errorMessage: "Rate limited",
				},
				status: "429",
			},
		});
		const { YggdrasilProtocolError, yggdrasilService } = await loadService();
		const file = new File(["png"], "skin.png", { type: "image/png" });

		const upload = yggdrasilService.uploadTexture({
			accessToken: "token-1",
			file,
			textureType: "skin",
			uuid: "profile-uuid",
		});
		await expect(upload).rejects.toBeInstanceOf(YggdrasilProtocolError);
		await expect(upload).rejects.toMatchObject({
			error: "ForbiddenOperationException",
			message: "Rate limited",
			status: 429,
		});
	});

	it.each([
		["missing response", new Error("network down")],
		[
			"missing status",
			{ response: { data: { error: "x", errorMessage: "y" } } },
		],
		["missing data", { response: { status: 500 } }],
		["non-object data", { response: { data: "oops", status: 500 } }],
		["incomplete body", { response: { data: { error: "x" }, status: 400 } }],
		[
			"non-string fields",
			{
				response: {
					data: { error: 1, errorMessage: 2 },
					status: 400,
				},
			},
		],
	])("rethrows non-protocol errors unchanged: %s", async (_name, failure) => {
		apiMock.rootClientRequest.mockRejectedValue(failure);
		const { yggdrasilService } = await loadService();

		await expect(
			yggdrasilService.deleteTexture({
				accessToken: "token-1",
				textureType: "skin",
				uuid: "profile-uuid",
			}),
		).rejects.toBe(failure);
	});
});
