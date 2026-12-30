import { afterEach, describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";
import { ResourceCache } from "./resourceCache";

afterEach(() => {
	vi.useRealTimers();
});

describe("ResourceCache", () => {
	it("deduplicates concurrent loads within the TTL and refreshes after expiry", async () => {
		vi.useFakeTimers();
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const loader = vi.fn(async () => "value");

		const first = cache.load("k", loader);
		const second = cache.load("k", loader);
		expect(second).not.toBe(first);
		await expect(Promise.all([first, second])).resolves.toEqual([
			"value",
			"value",
		]);
		expect(loader).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(59_999);
		await cache.load("k", loader);
		expect(loader).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(1);
		await cache.load("k", loader);
		expect(loader).toHaveBeenCalledTimes(2);
	});

	it("evicts a failed entry so the next caller retries", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const loader = vi
			.fn<() => Promise<string>>()
			.mockRejectedValueOnce(new Error("boom"))
			.mockResolvedValueOnce("recovered");

		await expect(cache.load("k", () => loader())).rejects.toThrow("boom");
		await expect(cache.load("k", () => loader())).resolves.toBe("recovered");
		expect(loader).toHaveBeenCalledTimes(2);
	});

	it("force bypasses a live entry and keeps the fresh result", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const loader = vi
			.fn<() => Promise<string>>()
			.mockResolvedValueOnce("stale")
			.mockResolvedValueOnce("fresh");

		await expect(cache.load("k", () => loader())).resolves.toBe("stale");
		await expect(
			cache.load("k", () => loader(), { force: true }),
		).resolves.toBe("fresh");
		await expect(cache.load("k", () => loader())).resolves.toBe("fresh");
		expect(loader).toHaveBeenCalledTimes(2);
	});

	it("evicts the least recently used entry when over capacity", async () => {
		const cache = new ResourceCache<string>({ maxEntries: 2, ttlMs: 60_000 });
		const loaderA = vi.fn(async () => "a");
		const loaderB = vi.fn(async () => "b");
		const loaderC = vi.fn(async () => "c");

		await cache.load("a", loaderA);
		await cache.load("b", loaderB);
		// Touch "a" so "b" becomes the least recently used key.
		await cache.load("a", loaderA);
		await cache.load("c", loaderC);

		expect(cache.has("a")).toBe(true);
		expect(cache.has("b")).toBe(false);
		expect(cache.has("c")).toBe(true);
		await cache.load("b", loaderB);
		expect(loaderB).toHaveBeenCalledTimes(2);
	});

	it("cancels one consumer without aborting a request another consumer still needs", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const gate = deferred<string>();
		let underlyingSignal: AbortSignal | undefined;
		const loader = vi.fn((signal: AbortSignal) => {
			underlyingSignal = signal;
			return gate.promise;
		});
		const firstController = new AbortController();
		const secondController = new AbortController();

		const first = cache.load("k", loader, { signal: firstController.signal });
		const second = cache.load("k", loader, {
			signal: secondController.signal,
		});
		firstController.abort();

		await expect(first).rejects.toMatchObject({ name: "AbortError" });
		expect(underlyingSignal?.aborted).toBe(false);
		expect(loader).toHaveBeenCalledTimes(1);

		gate.resolve("shared");
		await expect(second).resolves.toBe("shared");
	});

	it("aborts the underlying request when its last consumer leaves", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const gate = deferred<string>();
		let underlyingSignal: AbortSignal | undefined;
		const loader = vi.fn((signal: AbortSignal) => {
			underlyingSignal = signal;
			return gate.promise;
		});
		const controller = new AbortController();

		const pending = cache.load("k", loader, { signal: controller.signal });
		controller.abort();

		await expect(pending).rejects.toMatchObject({ name: "AbortError" });
		expect(underlyingSignal?.aborted).toBe(true);
		expect(cache.has("k")).toBe(false);
	});

	it("rejects an already-aborted consumer without starting a request", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const loader = vi.fn(async () => "value");
		const controller = new AbortController();
		controller.abort();

		await expect(
			cache.load("k", loader, { signal: controller.signal }),
		).rejects.toMatchObject({ name: "AbortError" });
		expect(loader).not.toHaveBeenCalled();
	});

	it("invalidates one key, aborts its pending request, and clears everything", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const gate = deferred<string>();
		let signal: AbortSignal | undefined;
		const pending = cache.load("pending", (requestSignal) => {
			signal = requestSignal;
			return gate.promise;
		});
		await cache.load("settled", async () => "value");

		cache.invalidate("pending");
		expect(signal?.aborted).toBe(true);
		expect(cache.has("pending")).toBe(false);
		expect(cache.has("settled")).toBe(true);

		cache.clear();
		expect(cache.has("settled")).toBe(false);
		await expect(pending).rejects.toMatchObject({ name: "AbortError" });
	});

	it("detaches an in-flight load without aborting it when asked", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const gate = deferred<string>();
		let signal: AbortSignal | undefined;
		const pending = cache.load("me", (requestSignal) => {
			signal = requestSignal;
			return gate.promise;
		});

		cache.invalidate("me", { abortInFlight: false });
		expect(signal?.aborted).toBe(false);
		expect(cache.has("me")).toBe(false);

		const fresh = cache.load("me", async () => "fresh");
		await expect(fresh).resolves.toBe("fresh");
		gate.resolve("detached");
		await expect(pending).resolves.toBe("detached");
		expect(signal?.aborted).toBe(false);
	});

	it("update() only applies to a fresh settled value and reports whether it did", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const loader = vi.fn(async () => "initial");

		expect(cache.update("k", () => "missing")).toBe(false);

		await cache.load("k", loader);
		expect(cache.update("k", (current) => `${current}+local`)).toBe(true);
		await expect(cache.load("k", loader)).resolves.toBe("initial+local");
		expect(loader).toHaveBeenCalledTimes(1);
	});

	it("update() ignores an in-flight or expired entry", async () => {
		vi.useFakeTimers();
		const cache = new ResourceCache<string>({ ttlMs: 1_000 });
		const gate = deferred<string>();
		const pending = cache.load("k", () => gate.promise);

		expect(cache.update("k", () => "pending")).toBe(false);
		gate.resolve("value");
		await expect(pending).resolves.toBe("value");

		vi.advanceTimersByTime(1_000);
		expect(cache.update("k", () => "expired")).toBe(false);
	});

	it("set() seeds a fresh settled value and supersedes an in-flight request", async () => {
		const cache = new ResourceCache<string>({ ttlMs: 60_000 });
		const gate = deferred<string>();
		let signal: AbortSignal | undefined;
		const pending = cache.load("k", (requestSignal) => {
			signal = requestSignal;
			return gate.promise;
		});

		cache.set("k", "seeded");
		expect(signal?.aborted).toBe(true);
		await expect(cache.load("k", async () => "loaded")).resolves.toBe("seeded");
		await expect(pending).rejects.toMatchObject({ name: "AbortError" });
	});
});
