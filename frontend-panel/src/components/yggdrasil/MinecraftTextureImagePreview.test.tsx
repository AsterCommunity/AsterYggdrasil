import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MinecraftTextureImagePreview } from "./MinecraftTextureImagePreview";

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (reason?: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, reject, resolve };
}

function pngResponse(status = 200): Response {
	return {
		blob: async () => new Blob(["png-bytes"], { type: "image/png" }),
		ok: status >= 200 && status < 300,
		status,
	} as Response;
}

const objectUrls: string[] = [];
let objectUrlCounter = 0;

beforeEach(() => {
	objectUrls.length = 0;
	vi.stubGlobal("URL", {
		...URL,
		createObjectURL: vi.fn(() => {
			objectUrlCounter += 1;
			const url = `blob:test-${objectUrlCounter}`;
			objectUrls.push(url);
			return url;
		}),
		revokeObjectURL: vi.fn(),
	});
	vi.spyOn(globalThis, "fetch").mockResolvedValue({
		ok: true,
		status: 200,
		blob: async () => new Blob(["png-bytes"], { type: "image/png" }),
	} as Response);
});

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("MinecraftTextureImagePreview", () => {
	it("renders the source texture with pixelated image constraints", async () => {
		render(
			<MinecraftTextureImagePreview
				alt="Skin texture preview"
				aspect="portrait"
				textureUrl="/textures/skin.png"
			/>,
		);

		const image = screen.getByRole("img", { name: "Skin texture preview" });
		expect(image).toHaveAttribute("src", "/textures/skin.png");
		expect(image).toHaveAttribute("crossorigin", "anonymous");
		expect(image).toHaveClass("[image-rendering:pixelated]");
		expect(image.parentElement).toHaveClass("aspect-[4/5]");
		expect(image.parentElement).toHaveClass("overflow-hidden");
		await waitFor(() => {
			expect(globalThis.fetch).not.toHaveBeenCalled();
		});
	});

	it("shows the cropped cape front face without polling a preview", async () => {
		render(
			<MinecraftTextureImagePreview
				alt="Cape front"
				previewUrl="/texture-previews/cape.png"
				textureType="cape"
				textureUrl="/textures/cape.png"
			/>,
		);

		const image = screen.getByRole("img", { name: "Cape front" });
		expect(image).toHaveAttribute("src", "/textures/cape.png");
		expect(image.parentElement).toHaveAttribute(
			"data-slot",
			"minecraft-cape-face",
		);
		expect(image.parentElement).toHaveClass("aspect-[10/16]");
		await waitFor(() => {
			expect(globalThis.fetch).not.toHaveBeenCalled();
		});
	});

	it("fetches the generated preview and swaps it in over the source texture", async () => {
		render(
			<MinecraftTextureImagePreview
				alt="Cape texture preview"
				previewUrl="/texture-previews/cape.png"
				textureUrl="/textures/cape.png"
			/>,
		);

		// Before the fetch resolves the raw texture is shown, so a cold cache
		// never renders an empty frame.
		const image = screen.getByRole("img", { name: "Cape texture preview" });
		expect(image).toHaveAttribute("src", "/textures/cape.png");
		expect(image.parentElement).toHaveClass("aspect-square");

		await waitFor(() => {
			expect(image.getAttribute("src")).toMatch(/^blob:/);
		});
		expect(objectUrls).toHaveLength(1);
		expect(globalThis.fetch).toHaveBeenCalledWith(
			"/texture-previews/cape.png",
			expect.objectContaining({ headers: { Accept: "image/png" } }),
		);
	});

	it("keeps the raw texture when the preview is missing (404)", async () => {
		vi.mocked(globalThis.fetch).mockResolvedValue(pngResponse(404));
		render(
			<MinecraftTextureImagePreview
				alt="Missing preview"
				previewUrl="/texture-previews/missing.png"
				textureUrl="/textures/missing.png"
			/>,
		);

		await waitFor(() => {
			expect(globalThis.fetch).toHaveBeenCalledTimes(1);
		});
		const image = await screen.findByRole("img", { name: "Missing preview" });
		expect(image).toHaveAttribute("src", "/textures/missing.png");
		expect(URL.createObjectURL).not.toHaveBeenCalled();
	});

	it("keeps the raw texture when the preview request fails with a server error (500)", async () => {
		vi.mocked(globalThis.fetch).mockResolvedValue(pngResponse(500));
		render(
			<MinecraftTextureImagePreview
				alt="Broken preview"
				previewUrl="/texture-previews/broken.png"
				textureUrl="/textures/broken.png"
			/>,
		);

		await waitFor(() => {
			expect(globalThis.fetch).toHaveBeenCalledTimes(1);
		});
		const image = await screen.findByRole("img", { name: "Broken preview" });
		expect(image).toHaveAttribute("src", "/textures/broken.png");
		expect(URL.createObjectURL).not.toHaveBeenCalled();
	});

	it("falls back to the raw texture when reading the preview body fails", async () => {
		vi.mocked(globalThis.fetch).mockResolvedValue({
			blob: async () => {
				throw new Error("stream interrupted");
			},
			ok: true,
			status: 200,
		} as Response);
		vi.useFakeTimers();
		try {
			render(
				<MinecraftTextureImagePreview
					alt="Interrupted preview"
					previewUrl="/texture-previews/interrupted.png"
					textureUrl="/textures/interrupted.png"
				/>,
			);

			// The first body read failure retries after the default 2s delay.
			await act(async () => {
				await Promise.resolve();
			});
			expect(globalThis.fetch).toHaveBeenCalledTimes(1);
			expect(URL.createObjectURL).not.toHaveBeenCalled();

			await act(async () => {
				await vi.advanceTimersByTimeAsync(2000);
			});
			expect(globalThis.fetch).toHaveBeenCalledTimes(2);
			expect(
				screen.getByRole("img", { name: "Interrupted preview" }),
			).toHaveAttribute("src", "/textures/interrupted.png");
		} finally {
			vi.useRealTimers();
		}
	});

	it("aborts an in-flight preview request on unmount and never creates an object URL", async () => {
		const pending = deferred<Response>();
		const fetchMock = vi
			.mocked(globalThis.fetch)
			.mockImplementation(() => pending.promise);
		const { unmount } = render(
			<MinecraftTextureImagePreview
				alt="Canceled preview"
				previewUrl="/texture-previews/canceled.png"
				textureUrl="/textures/canceled.png"
			/>,
		);

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const signal = fetchMock.mock.calls[0]?.[1]?.signal as AbortSignal;
		expect(signal.aborted).toBe(false);

		unmount();
		expect(signal.aborted).toBe(true);

		await act(async () => {
			pending.resolve(pngResponse(200));
			await pending.promise;
		});
		expect(URL.createObjectURL).not.toHaveBeenCalled();
		expect(URL.revokeObjectURL).not.toHaveBeenCalled();
	});

	it("aborts the previous preview request and revokes its object URL when the preview URL changes", async () => {
		const first = deferred<Response>();
		const second = deferred<Response>();
		const fetchMock = vi
			.mocked(globalThis.fetch)
			.mockImplementationOnce(() => first.promise)
			.mockImplementationOnce(() => second.promise);
		const { rerender } = render(
			<MinecraftTextureImagePreview
				alt="Switching preview"
				previewUrl="/texture-previews/first.png"
				textureUrl="/textures/first.png"
			/>,
		);
		const firstSignal = fetchMock.mock.calls[0]?.[1]?.signal as AbortSignal;

		await act(async () => {
			first.resolve(pngResponse(200));
			await first.promise;
		});
		await waitFor(() => {
			expect(objectUrls).toHaveLength(1);
			expect(
				screen.getByRole("img", { name: "Switching preview" }),
			).toHaveAttribute("src", objectUrls[0]);
		});

		rerender(
			<MinecraftTextureImagePreview
				alt="Switching preview"
				previewUrl="/texture-previews/second.png"
				textureUrl="/textures/second.png"
			/>,
		);
		expect(firstSignal.aborted).toBe(true);
		expect(URL.revokeObjectURL).toHaveBeenCalledWith(objectUrls[0]);

		await act(async () => {
			second.resolve(pngResponse(200));
			await second.promise;
		});
		await waitFor(() => {
			expect(objectUrls).toHaveLength(2);
			expect(
				screen.getByRole("img", { name: "Switching preview" }),
			).toHaveAttribute("src", objectUrls[1]);
		});
		expect(globalThis.fetch).toHaveBeenNthCalledWith(
			1,
			"/texture-previews/first.png",
			expect.objectContaining({ headers: { Accept: "image/png" } }),
		);
		expect(globalThis.fetch).toHaveBeenNthCalledWith(
			2,
			"/texture-previews/second.png",
			expect.objectContaining({ headers: { Accept: "image/png" } }),
		);
	});

	it("passes absolute preview and texture URLs through unchanged", async () => {
		render(
			<MinecraftTextureImagePreview
				alt="Remote preview"
				previewUrl="https://cdn.example.test/preview.png"
				textureUrl="https://cdn.example.test/raw.png"
			/>,
		);

		await waitFor(() => {
			expect(globalThis.fetch).toHaveBeenCalledWith(
				"https://cdn.example.test/preview.png",
				expect.objectContaining({ headers: { Accept: "image/png" } }),
			);
		});
		await waitFor(() => {
			expect(objectUrls).toHaveLength(1);
			expect(
				screen.getByRole("img", { name: "Remote preview" }),
			).toHaveAttribute("src", objectUrls[0]);
		});
	});

	it("does not fetch when the preview URL is an empty string", async () => {
		render(
			<MinecraftTextureImagePreview
				alt="Empty preview URL"
				previewUrl=""
				textureUrl="/textures/plain.png"
			/>,
		);

		expect(
			screen.getByRole("img", { name: "Empty preview URL" }),
		).toHaveAttribute("src", "/textures/plain.png");
		await act(async () => {
			await Promise.resolve();
		});
		expect(globalThis.fetch).not.toHaveBeenCalled();
	});
});
