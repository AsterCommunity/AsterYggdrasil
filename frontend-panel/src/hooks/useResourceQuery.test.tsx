import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";
import { useResourceQuery } from "./useResourceQuery";

function abortError() {
	return new DOMException("Aborted", "AbortError");
}

describe("useResourceQuery", () => {
	it("loads data and reloads with force so caches refresh", async () => {
		const load = vi.fn(async ({ force }: { force: boolean }) =>
			force ? "fresh" : "initial",
		);
		const { result } = renderHook(() =>
			useResourceQuery<string>({ deps: [1], load }),
		);

		await waitFor(() => expect(result.current.data).toBe("initial"));
		expect(load).toHaveBeenLastCalledWith({
			force: false,
			signal: expect.any(AbortSignal),
		});

		let forced: string | null = null;
		await act(async () => {
			forced = await result.current.reload();
		});
		expect(forced).toBe("fresh");
		expect(load).toHaveBeenLastCalledWith({
			force: true,
			signal: expect.any(AbortSignal),
		});
		expect(result.current.data).toBe("fresh");
	});

	it("aborts the in-flight request on unmount without reporting the cancellation", async () => {
		const onError = vi.fn();
		const signals: AbortSignal[] = [];
		const load = vi.fn(({ signal }: { signal: AbortSignal }) => {
			signals.push(signal);
			return new Promise<string>((_, reject) => {
				signal.addEventListener("abort", () => reject(abortError()), {
					once: true,
				});
			});
		});
		const { unmount } = renderHook(() =>
			useResourceQuery<string>({ clearOnError: true, deps: [], load, onError }),
		);

		await waitFor(() => expect(load).toHaveBeenCalledTimes(1));
		unmount();
		expect(signals[0]?.aborted).toBe(true);
		await Promise.resolve();
		await Promise.resolve();
		expect(onError).not.toHaveBeenCalled();
	});

	it("ignores canceled rejections and never calls onError", async () => {
		const onError = vi.fn();
		const load = vi.fn(async () => {
			throw abortError();
		});
		const { result } = renderHook(() =>
			useResourceQuery<string>({
				clearOnError: true,
				deps: [],
				load,
				onError,
			}),
		);

		await waitFor(() => expect(result.current.loading).toBe(false));
		expect(result.current.error).toBeNull();
		expect(onError).not.toHaveBeenCalled();
	});

	it("aborts the previous request and discards stale responses when deps change", async () => {
		const first = deferred<string>();
		const second = deferred<string>();
		let firstSignal: AbortSignal | undefined;
		const load = vi
			.fn()
			.mockImplementationOnce(({ signal }: { signal: AbortSignal }) => {
				firstSignal = signal;
				return first.promise;
			})
			.mockImplementationOnce(() => second.promise);
		const { result, rerender } = renderHook(
			({ deps }: { deps: string[] }) =>
				useResourceQuery<string>({ deps, load }),
			{ initialProps: { deps: ["a"] } },
		);

		await waitFor(() => expect(load).toHaveBeenCalledTimes(1));
		rerender({ deps: ["b"] });
		await waitFor(() => expect(load).toHaveBeenCalledTimes(2));
		expect(firstSignal?.aborted).toBe(true);

		await act(async () => {
			second.resolve("fresh");
		});
		await waitFor(() => expect(result.current.data).toBe("fresh"));

		await act(async () => {
			first.resolve("stale");
		});
		expect(result.current.data).toBe("fresh");
	});

	it("clears data on error when clearOnError is set and keeps it otherwise", async () => {
		let fail = false;
		const onError = vi.fn();
		const load = vi.fn(async () => {
			if (fail) throw new Error("load failed");
			return "kept";
		});
		const { result, rerender } = renderHook(
			({ clearOnError }: { clearOnError: boolean }) =>
				useResourceQuery<string>({
					clearOnError,
					deps: [],
					load,
					onError,
				}),
			{ initialProps: { clearOnError: false } },
		);

		await waitFor(() => expect(result.current.data).toBe("kept"));
		fail = true;
		await act(async () => {
			await result.current.reload();
		});
		expect(result.current.data).toBe("kept");
		expect(result.current.error).toBeTruthy();
		expect(onError).toHaveBeenCalledTimes(1);

		rerender({ clearOnError: true });
		await act(async () => {
			await result.current.reload();
		});
		expect(result.current.data).toBeNull();
	});

	it("does not load while disabled and clears data when disabled", async () => {
		const load = vi.fn(async () => "value");
		const { result, rerender } = renderHook(
			({ enabled }: { enabled: boolean }) =>
				useResourceQuery<string>({ deps: [], enabled, load }),
			{ initialProps: { enabled: false } },
		);

		expect(load).not.toHaveBeenCalled();
		expect(result.current.loading).toBe(false);

		rerender({ enabled: true });
		await waitFor(() => expect(result.current.data).toBe("value"));
		expect(load).toHaveBeenCalledTimes(1);

		rerender({ enabled: false });
		await waitFor(() => expect(result.current.data).toBeNull());
		expect(result.current.loading).toBe(false);
	});
});
