import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MinecraftTextureMetadata } from "@/types/api";

const serviceMock = vi.hoisted(() => ({
	listTextures: vi.fn(),
}));

const loggerMock = vi.hoisted(() => ({
	warn: vi.fn(),
}));

const httpMock = vi.hoisted(() => ({
	isRequestCanceled: vi.fn((error: unknown) => {
		return (
			typeof error === "object" &&
			error !== null &&
			"name" in error &&
			error.name === "CanceledError"
		);
	}),
}));

vi.mock("@/services/adminService", () => ({
	adminMinecraftProfileService: serviceMock,
}));

vi.mock("@/services/http", () => httpMock);

vi.mock("@/lib/logger", () => ({
	logger: loggerMock,
}));

import {
	findBoundSkinTexture,
	loadMinecraftProfileSkinUrl,
} from "./minecraftSkins";

function texture(
	overrides: Partial<MinecraftTextureMetadata> = {},
): MinecraftTextureMetadata {
	return {
		id: 1,
		url: "/textures/skin.png",
		hash: "abc",
		texture_type: "skin",
		source: "bound",
		file_name: "skin.png",
		file_size: 100,
		width: 64,
		height: 64,
		uploaded_at: "2026-01-01T00:00:00Z",
		...overrides,
	} as MinecraftTextureMetadata;
}

beforeEach(() => {
	serviceMock.listTextures.mockReset();
	loggerMock.warn.mockReset();
});

describe("findBoundSkinTexture", () => {
	it("finds the first bound skin texture", () => {
		const bound = texture({ id: 2 });
		expect(
			findBoundSkinTexture([
				texture({ id: 1, source: "uploaded" }),
				texture({ id: 3, texture_type: "cape" }),
				bound,
			]),
		).toBe(bound);
	});

	it("returns undefined when no bound skin exists", () => {
		expect(findBoundSkinTexture([])).toBeUndefined();
		expect(
			findBoundSkinTexture([texture({ source: "library" })]),
		).toBeUndefined();
	});
});

describe("loadMinecraftProfileSkinUrl", () => {
	it("returns the URL of the bound skin", async () => {
		serviceMock.listTextures.mockResolvedValue([
			texture({ url: "https://cdn.example.com/skin.png" }),
		]);
		const controller = new AbortController();

		await expect(
			loadMinecraftProfileSkinUrl("profile-uuid", controller.signal),
		).resolves.toBe("https://cdn.example.com/skin.png");
		expect(serviceMock.listTextures).toHaveBeenCalledWith(
			"profile-uuid",
			controller.signal,
		);
	});

	it("returns null when no bound skin is available", async () => {
		serviceMock.listTextures.mockResolvedValue([]);
		await expect(
			loadMinecraftProfileSkinUrl("profile-uuid"),
		).resolves.toBeNull();
	});

	it("logs unexpected failures and returns null", async () => {
		const error = new Error("boom");
		serviceMock.listTextures.mockRejectedValue(error);

		await expect(
			loadMinecraftProfileSkinUrl("profile-uuid"),
		).resolves.toBeNull();
		expect(loggerMock.warn).toHaveBeenCalledWith(
			"Failed to load Minecraft profile skin avatar",
			error,
		);
	});

	it("does not log canceled requests", async () => {
		serviceMock.listTextures.mockRejectedValue({ name: "CanceledError" });

		await expect(
			loadMinecraftProfileSkinUrl("profile-uuid"),
		).resolves.toBeNull();
		expect(loggerMock.warn).not.toHaveBeenCalled();
	});
});
