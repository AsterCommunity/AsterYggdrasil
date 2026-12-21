import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type BroadcastListener = (event: MessageEvent) => void;

const broadcastChannels = new Set<MockBroadcastChannel>();

class MockBroadcastChannel {
	name: string;
	listeners = new Set<BroadcastListener>();
	closed = false;

	constructor(name: string) {
		this.name = name;
		broadcastChannels.add(this);
	}

	addEventListener(type: string, listener: BroadcastListener) {
		if (type === "message") {
			this.listeners.add(listener);
		}
	}

	removeEventListener(type: string, listener: BroadcastListener) {
		if (type === "message") {
			this.listeners.delete(listener);
		}
	}

	postMessage(data: unknown) {
		for (const channel of broadcastChannels) {
			if (channel === this || channel.closed || channel.name !== this.name) {
				continue;
			}
			for (const listener of channel.listeners) {
				listener(new MessageEvent("message", { data }));
			}
		}
	}

	close() {
		this.closed = true;
		broadcastChannels.delete(this);
	}
}

async function loadModule() {
	vi.resetModules();
	return await import("@/lib/crossTabRefresh");
}

type CrossTabRefreshModule = Awaited<ReturnType<typeof loadModule>>;

async function loadModuleForTab(tabId: string): Promise<CrossTabRefreshModule> {
	vi.resetModules();
	let sequence = 0;
	const randomUUID = vi.fn(() => {
		sequence += 1;
		return `${tabId}-lock-${sequence}`;
	});
	randomUUID.mockReturnValueOnce(tabId);
	vi.stubGlobal("crypto", { randomUUID });
	return await import("@/lib/crossTabRefresh");
}

function setRefreshLock(
	options: {
		expiresAt?: number;
		lockId?: string;
		ownerId?: string;
		updatedAt?: number | undefined;
	} = {},
) {
	const {
		expiresAt = Date.now() + 15_000,
		lockId = "peer-lock",
		ownerId = "peer-tab",
	} = options;
	const hasUpdatedAt = Object.hasOwn(options, "updatedAt");
	const updatedAt = hasUpdatedAt ? options.updatedAt : Date.now();
	const lock = {
		ownerId,
		lockId,
		expiresAt,
		...(updatedAt === undefined ? {} : { updatedAt }),
	};
	localStorage.setItem("aster-auth-refresh-lock", JSON.stringify(lock));
}

function setRefreshEvent({
	createdAt = Date.now(),
	failureKind,
	lockId = "peer-lock",
	ownerId = "peer-tab",
	status = "success",
}: {
	createdAt?: number;
	failureKind?: "auth" | "transient";
	lockId?: string;
	ownerId?: string;
	status?: "success" | "failure";
} = {}) {
	localStorage.setItem(
		"aster-auth-refresh-event",
		JSON.stringify({
			ownerId,
			lockId,
			status,
			...(failureKind ? { failureKind } : {}),
			createdAt,
		}),
	);
}

function dispatchRefreshEvent({
	createdAt = Date.now(),
	failureKind,
	lockId = "peer-lock",
	ownerId = "peer-tab",
	status = "success",
}: {
	createdAt?: number;
	failureKind?: "auth" | "transient";
	lockId?: string;
	ownerId?: string;
	status?: "success" | "failure";
} = {}) {
	window.dispatchEvent(
		new StorageEvent("storage", {
			key: "aster-auth-refresh-event",
			newValue: JSON.stringify({
				ownerId,
				lockId,
				status,
				...(failureKind ? { failureKind } : {}),
				createdAt,
			}),
		}),
	);
}

function readRefreshLock(): {
	expiresAt: number;
	lockId: string;
	ownerId: string;
} {
	return JSON.parse(
		localStorage.getItem("aster-auth-refresh-lock") ?? "{}",
	) as {
		expiresAt: number;
		lockId: string;
		ownerId: string;
	};
}

describe("cross-tab refresh handover", () => {
	beforeEach(() => {
		localStorage.clear();
		broadcastChannels.clear();
		vi.useRealTimers();
	});

	afterEach(() => {
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
		vi.resetAllMocks();
		vi.useRealTimers();
	});

	it("waits for a newer peer lock when the original peer lease expires", async () => {
		vi.useFakeTimers();

		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({
			expiresAt: Date.now() + 1_000,
			lockId: "first-lock",
			ownerId: "first-peer",
		});

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.advanceTimersByTimeAsync(900);
		setRefreshLock({
			expiresAt: Date.now() + 5_000,
			lockId: "second-lock",
			ownerId: "second-peer",
		});
		await vi.advanceTimersByTimeAsync(100);

		expect(refresh).not.toHaveBeenCalled();
		dispatchRefreshEvent({
			lockId: "second-lock",
			ownerId: "second-peer",
		});

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("ignores a late old owner result after a newer peer lock takes over", async () => {
		vi.useFakeTimers();

		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({
			expiresAt: Date.now() + 1_000,
			lockId: "first-lock",
			ownerId: "first-peer",
		});

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.advanceTimersByTimeAsync(900);
		setRefreshLock({
			expiresAt: Date.now() + 5_000,
			lockId: "second-lock",
			ownerId: "second-peer",
		});
		await vi.advanceTimersByTimeAsync(100);
		dispatchRefreshEvent({
			lockId: "first-lock",
			ownerId: "first-peer",
		});
		await Promise.resolve();

		expect(refresh).not.toHaveBeenCalled();
		dispatchRefreshEvent({
			lockId: "second-lock",
			ownerId: "second-peer",
		});

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("falls back to a local refresh when the peer lock expires without a result", async () => {
		vi.useFakeTimers();

		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({ expiresAt: Date.now() + 1_000 });

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.advanceTimersByTimeAsync(1_000);

		await expect(pending).resolves.toBe(true);
		expect(refresh).toHaveBeenCalledTimes(1);
		expect(localStorage.getItem("aster-auth-refresh-event")).toContain(
			'"status":"success"',
		);
	});

	it("uses a stored peer result at lock expiry instead of taking over", async () => {
		vi.useFakeTimers();

		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({ expiresAt: Date.now() + 1_000 });

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.advanceTimersByTimeAsync(900);
		setRefreshEvent();
		await vi.advanceTimersByTimeAsync(100);

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("throws when the retry deadline is already exceeded", async () => {
		const nowSpy = vi.spyOn(Date, "now");
		nowSpy.mockReturnValueOnce(0);
		nowSpy.mockReturnValue(45_001);
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);

		await expect(runWithCrossTabRefreshLock(refresh)).rejects.toThrow(
			"peer auth refresh timed out",
		);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("lets only one waiting tab take over when a peer owner dies", async () => {
		vi.useFakeTimers();
		vi.stubGlobal("BroadcastChannel", MockBroadcastChannel);
		let resolveA: (() => void) | null = null;
		let resolveB: (() => void) | null = null;
		const waiterA = await loadModuleForTab("waiter-a");
		const waiterB = await loadModuleForTab("waiter-b");
		const refreshA = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveA = resolve;
				}),
		);
		const refreshB = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveB = resolve;
				}),
		);
		setRefreshLock({
			expiresAt: Date.now() + 1_000,
			lockId: "dead-lock",
			ownerId: "dead-owner",
		});

		const pendingA = waiterA.runWithCrossTabRefreshLock(refreshA);
		const pendingB = waiterB.runWithCrossTabRefreshLock(refreshB);
		await vi.advanceTimersByTimeAsync(1_000);

		expect(refreshA.mock.calls.length + refreshB.mock.calls.length).toBe(1);
		const takeoverOwner = readRefreshLock().ownerId;
		expect(["waiter-a", "waiter-b"]).toContain(takeoverOwner);
		expect(refreshA).toHaveBeenCalledTimes(
			takeoverOwner === "waiter-a" ? 1 : 0,
		);
		expect(refreshB).toHaveBeenCalledTimes(
			takeoverOwner === "waiter-b" ? 1 : 0,
		);

		if (takeoverOwner === "waiter-a") {
			resolveA?.();
		} else {
			resolveB?.();
		}

		const results = await Promise.all([pendingA, pendingB]);
		expect(results).toEqual(
			takeoverOwner === "waiter-a" ? [true, false] : [false, true],
		);
		expect(refreshA.mock.calls.length + refreshB.mock.calls.length).toBe(1);
		expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();
		expect(broadcastChannels.size).toBe(0);
	});

	it("renews the lock while the local refresh is still running", async () => {
		vi.useFakeTimers();
		let resolveRefresh: (() => void) | null = null;
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveRefresh = resolve;
				}),
		);

		const pending = runWithCrossTabRefreshLock(refresh);
		expect(refresh).toHaveBeenCalledTimes(1);
		const firstLock = readRefreshLock();

		await vi.advanceTimersByTimeAsync(5_000);
		const renewedLock = readRefreshLock();

		expect(renewedLock.lockId).toBe(firstLock.lockId);
		expect(renewedLock.ownerId).toBe(firstLock.ownerId);
		expect(renewedLock.expiresAt).toBeGreaterThan(firstLock.expiresAt);

		resolveRefresh?.();
		await expect(pending).resolves.toBe(true);
		expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();

		await vi.advanceTimersByTimeAsync(5_000);
		expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();
	});

	it("stops renewing when another tab steals the local refresh lock", async () => {
		vi.useFakeTimers();
		let resolveRefresh: (() => void) | null = null;
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveRefresh = resolve;
				}),
		);

		const pending = runWithCrossTabRefreshLock(refresh);
		expect(refresh).toHaveBeenCalledTimes(1);
		setRefreshLock({
			ownerId: "other-tab",
			lockId: "stolen-lock",
		});
		const stolenLock = readRefreshLock();

		await vi.advanceTimersByTimeAsync(5_000);

		expect(readRefreshLock()).toEqual(stolenLock);
		resolveRefresh?.();
		await expect(pending).resolves.toBe(true);
		expect(readRefreshLock()).toEqual(stolenLock);
		expect(localStorage.getItem("aster-auth-refresh-event")).toBeNull();
	});

	it("broadcasts and closes the channel after a local refresh succeeds", async () => {
		vi.stubGlobal("BroadcastChannel", MockBroadcastChannel);
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		const received: unknown[] = [];
		const observer = new MockBroadcastChannel("aster-auth-refresh");
		observer.addEventListener("message", (event) => {
			received.push(event.data);
		});

		await expect(runWithCrossTabRefreshLock(refresh)).resolves.toBe(true);

		expect(received).toEqual([
			expect.objectContaining({
				status: "success",
			}),
		]);
		expect([...broadcastChannels]).toEqual([observer]);
		observer.close();
		expect(broadcastChannels.size).toBe(0);
	});

	it("writes refresh results when BroadcastChannel is unavailable", async () => {
		vi.stubGlobal("BroadcastChannel", undefined);
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);

		await expect(runWithCrossTabRefreshLock(refresh)).resolves.toBe(true);

		expect(refresh).toHaveBeenCalledTimes(1);
		expect(localStorage.getItem("aster-auth-refresh-event")).toContain(
			'"status":"success"',
		);
	});

	it("ignores stale events from a previous refresh round", async () => {
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({ lockId: "fresh-lock" });
		setRefreshEvent({ lockId: "stale-lock" });

		const pending = runWithCrossTabRefreshLock(refresh);
		dispatchRefreshEvent({ lockId: "fresh-lock" });

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("ignores events with the same lock id from a different owner", async () => {
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		setRefreshLock({ lockId: "colliding-lock", ownerId: "peer-tab" });

		const pending = runWithCrossTabRefreshLock(refresh);
		dispatchRefreshEvent({
			lockId: "colliding-lock",
			ownerId: "different-peer",
		});
		await Promise.resolve();
		expect(refresh).not.toHaveBeenCalled();
		dispatchRefreshEvent({
			lockId: "colliding-lock",
			ownerId: "peer-tab",
		});

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("ignores malformed stored json and malformed refresh events", async () => {
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);

		localStorage.setItem("aster-auth-refresh-lock", "{");
		await expect(runWithCrossTabRefreshLock(refresh)).resolves.toBe(true);
		expect(refresh).toHaveBeenCalledTimes(1);

		refresh.mockClear();
		setRefreshLock();
		localStorage.setItem("aster-auth-refresh-event", "{");
		const pending = runWithCrossTabRefreshLock(refresh);
		dispatchRefreshEvent();

		await expect(pending).resolves.toBe(false);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("ignores invalid lock shapes and refreshes locally", async () => {
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(async () => undefined);
		localStorage.setItem(
			"aster-auth-refresh-lock",
			JSON.stringify({
				ownerId: "peer-tab",
				lockId: "peer-lock",
				expiresAt: "soon",
			}),
		);

		await expect(runWithCrossTabRefreshLock(refresh)).resolves.toBe(true);

		expect(refresh).toHaveBeenCalledTimes(1);
		expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();
	});

	it("reports a failure event and releases the lock when local refresh fails", async () => {
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refreshError = new Error("refresh failed");
		const refresh = vi.fn(async () => {
			throw refreshError;
		});

		await expect(runWithCrossTabRefreshLock(refresh)).rejects.toBe(
			refreshError,
		);

		expect(refresh).toHaveBeenCalledTimes(1);
		expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();
		expect(
			JSON.parse(localStorage.getItem("aster-auth-refresh-event") ?? "{}"),
		).toMatchObject({
			status: "failure",
		});
	});

	it("does not release or report against a newer same-tab lock", async () => {
		let resolveRefresh: (() => void) | null = null;
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveRefresh = resolve;
				}),
		);

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.waitFor(() => {
			expect(refresh).toHaveBeenCalledTimes(1);
		});
		const firstLock = readRefreshLock();
		setRefreshLock({
			ownerId: firstLock.ownerId,
			lockId: "newer-same-tab-lock",
		});

		resolveRefresh?.();
		await expect(pending).resolves.toBe(true);

		expect(
			JSON.parse(localStorage.getItem("aster-auth-refresh-lock") ?? "{}"),
		).toMatchObject({
			ownerId: firstLock.ownerId,
			lockId: "newer-same-tab-lock",
		});
		expect(localStorage.getItem("aster-auth-refresh-event")).toBeNull();
	});

	it("does not release or report against a lock stolen by another tab", async () => {
		let resolveRefresh: (() => void) | null = null;
		const { runWithCrossTabRefreshLock } = await loadModule();
		const refresh = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					resolveRefresh = resolve;
				}),
		);

		const pending = runWithCrossTabRefreshLock(refresh);
		await vi.waitFor(() => {
			expect(refresh).toHaveBeenCalledTimes(1);
		});
		setRefreshLock({
			ownerId: "other-tab",
			lockId: "stolen-lock",
		});

		resolveRefresh?.();
		await expect(pending).resolves.toBe(true);

		expect(readRefreshLock()).toMatchObject({
			ownerId: "other-tab",
			lockId: "stolen-lock",
		});
		expect(localStorage.getItem("aster-auth-refresh-event")).toBeNull();
	});
});
