import { describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";
import { TtlPromiseCache } from "./ttlPromiseCache";

describe("TtlPromiseCache", () => {
	it("reuses the cached promise within the TTL and dedupes concurrent calls", async () => {
		vi.useFakeTimers();
		try {
			const cache = new TtlPromiseCache<string>(60_000);
			const loader = vi.fn(async () => "value");
			const key = "k";

			const first = cache.run(key, loader);
			const second = cache.run(key, loader);
			expect(second).toBe(first);
			expect(loader).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(59_999);
			const third = cache.run(key, loader);
			expect(third).toBe(first);
			expect(loader).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			await cache.run(key, loader);
			expect(loader).toHaveBeenCalledTimes(2);
		} finally {
			vi.useRealTimers();
		}
	});

	it("evicts a failed promise so the next call retries", async () => {
		const cache = new TtlPromiseCache<string>(60_000);
		const loader = vi
			.fn<() => Promise<string>>()
			.mockRejectedValueOnce(new Error("boom"))
			.mockResolvedValueOnce("recovered");

		await expect(cache.run("k", loader)).rejects.toThrow("boom");
		await expect(cache.run("k", loader)).resolves.toBe("recovered");
	});

	it("bypasses a live cache entry when force is set and keeps the fresh promise", async () => {
		const cache = new TtlPromiseCache<string>(60_000);
		const loader = vi
			.fn<() => Promise<string>>()
			.mockResolvedValueOnce("stale")
			.mockResolvedValueOnce("fresh");

		await expect(cache.run("k", loader)).resolves.toBe("stale");
		await expect(cache.run("k", loader, true)).resolves.toBe("fresh");
		await expect(cache.run("k", loader)).resolves.toBe("fresh");
	});

	it("clear() drops every entry", async () => {
		const cache = new TtlPromiseCache<string>(60_000);
		const loader = vi
			.fn<() => Promise<string>>()
			.mockResolvedValueOnce("one")
			.mockResolvedValueOnce("two");

		await cache.run("k", loader);
		cache.clear();
		expect(cache.has("k")).toBe(false);
		await expect(cache.run("k", loader)).resolves.toBe("two");
	});

	it("keeps a pending entry shareable past the ttl; the clock starts on settle", async () => {
		vi.useFakeTimers();
		try {
			const gate = deferred<string>();
			const loader = vi.fn(() => gate.promise);
			const cache = new TtlPromiseCache<string>(50);

			const first = cache.run("k", loader);
			vi.advanceTimersByTime(1_000);
			// Still in flight: a new caller joins the same promise instead of
			// fanning out a duplicate request.
			expect(cache.run("k", loader)).toBe(first);
			expect(loader).toHaveBeenCalledTimes(1);
			expect(cache.has("k")).toBe(true);

			gate.resolve("value");
			await first;
			// Settled now: the ttl window starts at this moment.
			expect(cache.run("k", loader)).toBe(first);
			vi.advanceTimersByTime(51);
			expect(cache.has("k")).toBe(false);
			cache.run("k", loader);
			expect(loader).toHaveBeenCalledTimes(2);
		} finally {
			vi.useRealTimers();
		}
	});

	it("force bypasses even a pending entry; the orphan settle leaves no trace", async () => {
		const gate = deferred<string>();
		const loader = vi.fn(() => gate.promise);
		const cache = new TtlPromiseCache<string>(60_000);

		const pending = cache.run("k", loader);
		const forced = cache.run("k", async () => "fresh", true);
		await expect(forced).resolves.toBe("fresh");
		// The superseded pending request settles later without disturbing the
		// fresh entry.
		gate.resolve("stale");
		await expect(pending).resolves.toBe("stale");
		await expect(cache.run("k", async () => "fresh")).resolves.toBe("fresh");
	});

	it("invalidate() drops a pending entry so the next call starts fresh", async () => {
		const gate = deferred<string>();
		const loader = vi.fn(() => gate.promise);
		const cache = new TtlPromiseCache<string>(60_000);

		const pending = cache.run("k", loader);
		cache.invalidate("k");
		const next = cache.run("k", async () => "fresh");
		expect(next).not.toBe(pending);
		await expect(next).resolves.toBe("fresh");
		gate.resolve("stale");
		await expect(pending).resolves.toBe("stale");
	});
});
