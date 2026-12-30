import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const ROOT_BASE_URL = "https://cdn.example.test";

vi.mock("@/config/app", async (importOriginal) => {
	const actual = await importOriginal<typeof import("@/config/app")>();
	return {
		...actual,
		resolveRootUrl: (url: string) => {
			if (!url || /^[a-z][a-z\d+.-]*:/i.test(url) || url.startsWith("//")) {
				return url;
			}
			return url.startsWith("/") ? `${ROOT_BASE_URL}${url}` : url;
		},
	};
});

import { usePollingTexturePreview } from "./usePollingTexturePreview";

type MockResponse = {
	status: number;
	headers: Map<string, string>;
	blob: () => Promise<Blob>;
};

function response(status: number): MockResponse {
	return {
		status,
		headers: new Map(),
		blob: async () => new Blob(["png"], { type: "image/png" }),
	};
}

beforeEach(() => {
	vi.stubGlobal("URL", {
		...URL,
		createObjectURL: vi.fn(() => "blob:root-base"),
		revokeObjectURL: vi.fn(),
	});
});

afterEach(() => {
	vi.unstubAllGlobals();
});

describe("usePollingTexturePreview rootBaseUrl resolution", () => {
	it("rebases the preview fetch url and the fallback source texture url", async () => {
		const fetchSpy = vi
			.spyOn(globalThis, "fetch")
			.mockResolvedValue(response(404) as unknown as Response);
		const { result } = renderHook(() =>
			usePollingTexturePreview(
				"/api/v1/pub/texture-previews/hash/a.png",
				"/textures/skin.png",
			),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledWith(
			`${ROOT_BASE_URL}/api/v1/pub/texture-previews/hash/a.png`,
			expect.objectContaining({ headers: { Accept: "image/png" } }),
		);
		expect(result.current).toEqual({
			kind: "source",
			src: `${ROOT_BASE_URL}/textures/skin.png`,
		});
	});

	it("keeps absolute resource urls as-is", async () => {
		const fetchSpy = vi.spyOn(globalThis, "fetch").mockResolvedValue({
			status: 200,
			headers: new Map(),
			blob: async () => new Blob(["png"]),
		} as unknown as Response);
		const { result } = renderHook(() =>
			usePollingTexturePreview(
				"https://assets.example.test/previews/a.png",
				"https://assets.example.test/textures/skin.png",
			),
		);

		await act(async () => {});
		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledWith(
			"https://assets.example.test/previews/a.png",
			expect.any(Object),
		);
		expect(result.current).toEqual({ kind: "preview", src: "blob:root-base" });
	});

	it("rebases the texture url when no preview url is supplied", async () => {
		const fetchSpy = vi.spyOn(globalThis, "fetch");
		const { result } = renderHook(() =>
			usePollingTexturePreview(null, "/textures/skin.png"),
		);

		await act(async () => {});
		expect(fetchSpy).not.toHaveBeenCalled();
		expect(result.current).toEqual({
			kind: "source",
			src: `${ROOT_BASE_URL}/textures/skin.png`,
		});
	});
});
