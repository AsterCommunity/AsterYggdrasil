import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { usePollingTexturePreview } from "./usePollingTexturePreview";

type MockResponse = {
	status: number;
	headers: Map<string, string>;
	blob: () => Promise<Blob>;
};

const objectUrls: string[] = [];
let objectUrlCounter = 0;

function response(
	status: number,
	options: {
		retryAfter?: string;
		blob?: () => Promise<Blob>;
	} = {},
): MockResponse {
	return {
		status,
		headers: new Map(
			options.retryAfter === undefined
				? []
				: [["retry-after", options.retryAfter]],
		),
		blob:
			options.blob ??
			(async () => new Blob(["png-bytes"], { type: "image/png" })),
	};
}

function stubFetch(
	impl: (
		url: string,
		init?: RequestInit,
	) => MockResponse | Promise<MockResponse>,
) {
	return vi
		.spyOn(globalThis, "fetch")
		.mockImplementation((input: RequestInfo | URL, init?: RequestInit) =>
			Promise.resolve(impl(String(input), init)),
		);
}

beforeEach(() => {
	vi.useFakeTimers();
	objectUrls.length = 0;
	vi.stubGlobal("URL", {
		...URL,
		createObjectURL: vi.fn(() => {
			objectUrlCounter += 1;
			const url = `blob:test-${objectUrlCounter}`;
			objectUrls.push(url);
			return url;
		}),
		revokeObjectURL: vi.fn((url: URL | string) => {
			const index = objectUrls.indexOf(String(url));
			if (index >= 0) objectUrls.splice(index, 1);
		}),
	});
});

afterEach(() => {
	vi.unstubAllGlobals();
	vi.useRealTimers();
});

describe("usePollingTexturePreview boundaries", () => {
	it("stops after the shared budget is exhausted by network failures", async () => {
		const fetchSpy = stubFetch(() => {
			throw new TypeError("network down");
		});
		const { result } = renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png", {
				maxTotalAttempts: 2,
			}),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
		expect(result.current).toEqual({
			kind: "source",
			src: "/textures/skin.png",
		});

		await act(async () => {
			await vi.advanceTimersByTimeAsync(2000);
		});
		expect(fetchSpy).toHaveBeenCalledTimes(2);
		expect(result.current).toEqual({
			kind: "source",
			src: "/textures/skin.png",
		});

		await act(async () => {
			await vi.advanceTimersByTimeAsync(60_000);
		});
		expect(fetchSpy).toHaveBeenCalledTimes(2);
	});

	it("stops a 202 stream immediately when the total budget is one attempt", async () => {
		const fetchSpy = stubFetch(() => response(202, { retryAfter: "1" }));
		const { result } = renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png", {
				maxTotalAttempts: 1,
			}),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
		expect(result.current).toEqual({
			kind: "source",
			src: "/textures/skin.png",
		});

		await act(async () => {
			await vi.advanceTimersByTimeAsync(60_000);
		});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
	});

	it("treats a zero Retry-After as missing and waits the default delay", async () => {
		let calls = 0;
		stubFetch(() => {
			calls += 1;
			return calls === 1 ? response(202, { retryAfter: "0" }) : response(200);
		});
		renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png"),
		);

		await act(async () => {});
		expect(fetch).toHaveBeenCalledTimes(1);
		await act(async () => {
			await vi.advanceTimersByTimeAsync(1999);
		});
		expect(fetch).toHaveBeenCalledTimes(1);
		await act(async () => {
			await vi.advanceTimersByTimeAsync(1);
		});
		await act(async () => {});
		expect(fetch).toHaveBeenCalledTimes(2);
	});

	it.each([204, 418])(
		"treats HTTP %i as terminal for the preview URL",
		async (status) => {
			const fetchSpy = stubFetch(() => response(status));
			const { result } = renderHook(() =>
				usePollingTexturePreview("/preview/a.png", "/textures/skin.png"),
			);

			await act(async () => {});
			expect(result.current).toEqual({
				kind: "source",
				src: "/textures/skin.png",
			});
			await act(async () => {
				await vi.advanceTimersByTimeAsync(60_000);
			});
			expect(fetchSpy).toHaveBeenCalledTimes(1);
		},
	);

	it("aborts the in-flight fetch on unmount and ignores a late response", async () => {
		let resolveFetch: ((value: MockResponse) => void) | undefined;
		let init: RequestInit | undefined;
		const fetchSpy = vi
			.spyOn(globalThis, "fetch")
			.mockImplementation(
				(_input: RequestInfo | URL, requestInit?: RequestInit) => {
					init = requestInit;
					return new Promise<MockResponse>((resolve) => {
						resolveFetch = resolve;
					});
				},
			);
		const { result, unmount } = renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png"),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledWith(
			"/preview/a.png",
			expect.objectContaining({
				headers: { Accept: "image/png" },
				signal: expect.any(AbortSignal),
			}),
		);
		expect(init?.signal?.aborted).toBe(false);

		unmount();
		expect(init?.signal?.aborted).toBe(true);

		await act(async () => {
			resolveFetch?.(response(200));
			await Promise.resolve();
		});
		expect(URL.createObjectURL).not.toHaveBeenCalled();
		expect(result.current).toEqual({
			kind: "source",
			src: "/textures/skin.png",
		});
	});

	it("clears a pending 202 retry timer on unmount", async () => {
		const fetchSpy = stubFetch(() => response(202, { retryAfter: "5" }));
		const { unmount } = renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png"),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(1);

		unmount();
		await act(async () => {
			await vi.advanceTimersByTimeAsync(60_000);
		});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
	});

	it("does not retry when reading the 200 response body is aborted", async () => {
		const fetchSpy = stubFetch(() =>
			response(200, {
				blob: async () => {
					throw new DOMException("Aborted", "AbortError");
				},
			}),
		);
		const { result } = renderHook(() =>
			usePollingTexturePreview("/preview/a.png", "/textures/skin.png"),
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
		expect(result.current).toEqual({
			kind: "source",
			src: "/textures/skin.png",
		});
		await act(async () => {
			await vi.advanceTimersByTimeAsync(60_000);
		});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
	});

	it("resets the cross-round budget when the preview url changes", async () => {
		const fetchSpy = stubFetch((url) => {
			if (url === "/preview/a.png") {
				return response(202, { retryAfter: "1" });
			}
			return response(200);
		});
		const { result, rerender } = renderHook(
			({ previewUrl }: { previewUrl: string }) =>
				usePollingTexturePreview(previewUrl, "/textures/skin.png", {
					maxAttempts: 1,
					maxTotalAttempts: 1,
				}),
			{ initialProps: { previewUrl: "/preview/a.png" } },
		);

		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(1);
		expect(result.current.kind).toBe("source");

		await act(async () => {
			rerender({ previewUrl: "/preview/b.png" });
		});
		await act(async () => {});
		await act(async () => {});
		expect(fetchSpy).toHaveBeenCalledTimes(2);
		expect(result.current.kind).toBe("preview");
	});
});
