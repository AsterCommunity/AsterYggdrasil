import { beforeEach, describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";

const authCheckMock = vi.hoisted(() => vi.fn());

vi.mock("@/services/authService", () => ({
	authService: {
		check: authCheckMock,
	},
}));

async function loadStore() {
	vi.resetModules();
	return await import("@/stores/initStatusStore");
}

beforeEach(() => {
	authCheckMock.mockReset();
});

describe("initStatusStore", () => {
	it("starts in the checking state with no answer yet", async () => {
		const { useInitStatusStore } = await loadStore();

		expect(useInitStatusStore.getState()).toMatchObject({
			checking: true,
			error: null,
			initialized: null,
		});
	});

	it("stores a successful initialization answer", async () => {
		authCheckMock.mockResolvedValueOnce({ initialized: true });
		const { useInitStatusStore } = await loadStore();

		await expect(useInitStatusStore.getState().check()).resolves.toBe(true);
		expect(authCheckMock).toHaveBeenCalledTimes(1);
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: false,
			error: null,
			initialized: true,
		});
	});

	it("caches a settled answer for both uninitialized and initialized states", async () => {
		authCheckMock.mockResolvedValueOnce({ initialized: false });
		const { useInitStatusStore } = await loadStore();

		await expect(useInitStatusStore.getState().check()).resolves.toBe(false);
		await expect(useInitStatusStore.getState().check()).resolves.toBe(false);
		expect(authCheckMock).toHaveBeenCalledTimes(1);

		useInitStatusStore.setState({ initialized: true });
		await expect(useInitStatusStore.getState().check()).resolves.toBe(true);
		expect(authCheckMock).toHaveBeenCalledTimes(1);
	});

	it("rechecks when forced even after a settled answer", async () => {
		authCheckMock
			.mockResolvedValueOnce({ initialized: false })
			.mockResolvedValueOnce({ initialized: true });
		const { useInitStatusStore } = await loadStore();

		await expect(useInitStatusStore.getState().check()).resolves.toBe(false);
		await expect(
			useInitStatusStore.getState().check({ force: true }),
		).resolves.toBe(true);
		expect(authCheckMock).toHaveBeenCalledTimes(2);
		expect(useInitStatusStore.getState().initialized).toBe(true);
	});

	it("deduplicates concurrent checks and force checks share the in-flight request", async () => {
		const gate = deferred<{ initialized: boolean }>();
		authCheckMock.mockReturnValue(gate.promise);
		const { useInitStatusStore } = await loadStore();

		const first = useInitStatusStore.getState().check();
		const second = useInitStatusStore.getState().check();
		const forced = useInitStatusStore.getState().check({ force: true });
		expect(useInitStatusStore.getState().checking).toBe(true);

		gate.resolve({ initialized: true });
		await expect(Promise.all([first, second, forced])).resolves.toEqual([
			true,
			true,
			true,
		]);
		expect(authCheckMock).toHaveBeenCalledTimes(1);
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: false,
			initialized: true,
		});
	});

	it("treats a failed check as initialized and records the error message", async () => {
		authCheckMock.mockRejectedValueOnce(new Error("database unreachable"));
		const { useInitStatusStore } = await loadStore();

		await expect(useInitStatusStore.getState().check()).resolves.toBe(true);
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: false,
			error: "database unreachable",
			initialized: true,
		});
	});

	it("uses a generic message when the failure is not an Error instance", async () => {
		authCheckMock.mockRejectedValueOnce("plain failure");
		const { useInitStatusStore } = await loadStore();

		await expect(useInitStatusStore.getState().check()).resolves.toBe(true);
		expect(useInitStatusStore.getState().error).toBe(
			"Initialization check failed",
		);
	});

	it("clears a previous error when a forced check starts", async () => {
		const gate = deferred<{ initialized: boolean }>();
		authCheckMock
			.mockRejectedValueOnce(new Error("first failure"))
			.mockReturnValueOnce(gate.promise);
		const { useInitStatusStore } = await loadStore();

		await useInitStatusStore.getState().check();
		expect(useInitStatusStore.getState().error).toBe("first failure");

		const retry = useInitStatusStore.getState().check({ force: true });
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: true,
			error: null,
		});

		gate.resolve({ initialized: false });
		await expect(retry).resolves.toBe(false);
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: false,
			error: null,
			initialized: false,
		});
	});

	it("marks initialized directly and resets back to the unchecked state", async () => {
		const { useInitStatusStore } = await loadStore();

		useInitStatusStore.getState().markInitialized();
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: false,
			error: null,
			initialized: true,
		});
		await expect(useInitStatusStore.getState().check()).resolves.toBe(true);
		expect(authCheckMock).not.toHaveBeenCalled();

		useInitStatusStore.getState().reset();
		expect(useInitStatusStore.getState()).toMatchObject({
			checking: true,
			error: null,
			initialized: null,
		});

		authCheckMock.mockResolvedValueOnce({ initialized: false });
		await expect(useInitStatusStore.getState().check()).resolves.toBe(false);
		expect(authCheckMock).toHaveBeenCalledTimes(1);
	});
});
