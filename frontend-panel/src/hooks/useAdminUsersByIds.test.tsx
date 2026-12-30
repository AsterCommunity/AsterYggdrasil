import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { adminLookupResource } from "@/services/adminLookupResource";
import { deferred } from "@/test/deferred";
import { createAdminUser } from "@/test/fixtures";
import { useAdminUsersByIds } from "./useAdminUsersByIds";

const adminUserServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminUserService: adminUserServiceMock,
	};
});

function user(id: number) {
	return createAdminUser({ id, username: `user-${id}` });
}

beforeEach(() => {
	adminUserServiceMock.get.mockReset();
	adminLookupResource.invalidateAll();
});

describe("useAdminUsersByIds", () => {
	it("dedupes, drops non-positive ids and sorts lookups before hydrating users", async () => {
		adminUserServiceMock.get.mockImplementation(async (id: number) => user(id));
		const { result } = renderHook(() =>
			useAdminUsersByIds([3, 1, 3, 0, -2, 2]),
		);

		await waitFor(() =>
			expect(result.current).toEqual({
				1: expect.objectContaining({ id: 1, username: "user-1" }),
				2: expect.objectContaining({ id: 2, username: "user-2" }),
				3: expect.objectContaining({ id: 3, username: "user-3" }),
			}),
		);

		expect(adminUserServiceMock.get).toHaveBeenCalledTimes(3);
		expect(adminUserServiceMock.get.mock.calls.map(([id]) => id)).toEqual([
			1, 2, 3,
		]);
		for (const [, signal] of adminUserServiceMock.get.mock.calls) {
			expect(signal).toBeInstanceOf(AbortSignal);
		}
	});

	it("stays idle without issuing requests when no positive ids are given", async () => {
		const empty = renderHook(() => useAdminUsersByIds([]));
		const invalid = renderHook(() => useAdminUsersByIds([0, -1, 0]));

		await act(async () => {
			await Promise.resolve();
		});

		expect(empty.result.current).toEqual({});
		expect(invalid.result.current).toEqual({});
		expect(adminUserServiceMock.get).not.toHaveBeenCalled();
	});

	it("resolves individual lookup failures to null without failing the rest", async () => {
		adminUserServiceMock.get.mockImplementation(async (id: number) => {
			if (id === 2) throw new Error("not found");
			return user(id);
		});
		const { result } = renderHook(() => useAdminUsersByIds([1, 2]));

		await waitFor(() =>
			expect(result.current).toEqual({
				1: expect.objectContaining({ id: 1 }),
				2: null,
			}),
		);
	});

	it("rethrows canceled lookups so the request query stays canceled", async () => {
		const first = deferred<ReturnType<typeof createAdminUser>>();
		const canceled = deferred<never>();
		adminUserServiceMock.get.mockImplementation((id: number) => {
			if (id === 1) return first.promise;
			return canceled.promise;
		});
		const { result } = renderHook(() => useAdminUsersByIds([1, 2]));

		await waitFor(() =>
			expect(adminUserServiceMock.get).toHaveBeenCalledTimes(2),
		);
		await act(async () => {
			first.resolve(user(1));
			canceled.reject(new DOMException("Aborted", "AbortError"));
			await Promise.resolve();
			await Promise.resolve();
		});

		// If cancellation had been swallowed to `null`, the partial map would
		// commit; rethrowing keeps the whole lookup from setting data.
		expect(result.current).toEqual({});
	});

	it("rethrows code-based cancel errors from axios consumers", async () => {
		const canceled = deferred<never>();
		adminUserServiceMock.get.mockReturnValue(canceled.promise);
		const { result } = renderHook(() => useAdminUsersByIds([4]));

		await waitFor(() => expect(adminUserServiceMock.get).toHaveBeenCalled());
		await act(async () => {
			canceled.reject({ code: "ERR_CANCELED" });
			await Promise.resolve();
			await Promise.resolve();
		});

		expect(result.current).toEqual({});
	});

	it("aborts the previous lookup signal when the id set changes", async () => {
		const first = deferred<ReturnType<typeof createAdminUser>>();
		const signals: AbortSignal[] = [];
		adminUserServiceMock.get.mockImplementation(
			(id: number, signal: AbortSignal) => {
				signals.push(signal);
				if (id === 1) return first.promise;
				return Promise.resolve(user(id));
			},
		);
		const { result, rerender } = renderHook(
			({ ids }: { ids: number[] }) => useAdminUsersByIds(ids),
			{ initialProps: { ids: [1] } },
		);

		await waitFor(() => expect(adminUserServiceMock.get).toHaveBeenCalled());
		rerender({ ids: [2] });

		await waitFor(() =>
			expect(result.current).toEqual({
				2: expect.objectContaining({ id: 2 }),
			}),
		);
		expect(signals[0]?.aborted).toBe(true);
		expect(signals[1]?.aborted).toBe(false);
	});

	it("shares cached and in-flight lookups across consumers", async () => {
		const pending = deferred<ReturnType<typeof createAdminUser>>();
		adminUserServiceMock.get.mockReturnValueOnce(pending.promise);
		const first = renderHook(() => useAdminUsersByIds([5]));
		const second = renderHook(() => useAdminUsersByIds([5]));

		await waitFor(() =>
			expect(adminUserServiceMock.get).toHaveBeenCalledTimes(1),
		);
		await act(async () => {
			pending.resolve(user(5));
		});

		await waitFor(() => {
			expect(first.result.current).toEqual({
				5: expect.objectContaining({ id: 5 }),
			});
			expect(second.result.current).toEqual({
				5: expect.objectContaining({ id: 5 }),
			});
		});
		first.unmount();
		second.unmount();

		const third = renderHook(() => useAdminUsersByIds([5]));
		await waitFor(() =>
			expect(third.result.current).toEqual({
				5: expect.objectContaining({ id: 5 }),
			}),
		);
		expect(adminUserServiceMock.get).toHaveBeenCalledTimes(1);

		third.unmount();
		adminUserServiceMock.get.mockResolvedValueOnce(user(5));
		adminLookupResource.invalidateAll();
		const fourth = renderHook(() => useAdminUsersByIds([5]));
		await waitFor(() =>
			expect(fourth.result.current).toEqual({
				5: expect.objectContaining({ id: 5 }),
			}),
		);
		expect(adminUserServiceMock.get).toHaveBeenCalledTimes(2);
	});
});
