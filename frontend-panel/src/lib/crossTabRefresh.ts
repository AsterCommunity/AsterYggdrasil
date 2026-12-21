import {
	readJsonStorageItem,
	removeStorageItem,
	STORAGE_KEYS,
	writeJsonStorageItem,
} from "@/lib/storage";

const REFRESH_CHANNEL_NAME = "aster-auth-refresh";
// Keep this below the backend same-client stale-refresh grace window. If a tab
// dies after the server rotates the refresh JTI but before it broadcasts the
// result, a waiter may take over with the old cookie when the lease expires.
const REFRESH_LOCK_TTL_MS = 10_000;
const REFRESH_LOCK_HEARTBEAT_MS = 1_000;
const REFRESH_LOCK_STALE_MS = 3_000;
const REFRESH_WAIT_TIMEOUT_MS = 45_000;

type RefreshFailureKind = "auth" | "transient";

/**
 * Non-sensitive session facts a winning tab shares with the tabs that adopt
 * its result. Optional members keep events written by tabs that predate a
 * member valid.
 */
export type CrossTabSessionFacts = {
	/** Epoch ms at which the rotated access token expires; absolute, so an
	 * adopting tab does not re-derive it and inherit the handover delay. */
	expiresAt?: number;
	/** Whether the rotated session is restricted to the access review. */
	accessReviewRequired?: boolean;
};

/** The refresh a lock caller runs; its return value is broadcast on success. */
type RefreshTask = () => Promise<CrossTabSessionFacts | undefined>;

/**
 * What `runWithCrossTabRefreshLock` reports: this tab ran the refresh, or a
 * peer's result answered for it (with the session facts the winner broadcast,
 * when its event carried them).
 */
export type CrossTabRefreshOutcome =
	| { refreshedLocally: true }
	| { refreshedLocally: false; peerSession?: CrossTabSessionFacts };

type RefreshLock = {
	ownerId: string;
	lockId: string;
	expiresAt: number;
	updatedAt?: number;
};

type RefreshEvent = {
	ownerId: string;
	lockId: string;
	status: "success" | "failure";
	failureKind?: RefreshFailureKind;
	fallback?: true;
	expiresAt?: number;
	accessReviewRequired?: boolean;
	createdAt: number;
};

type PeerWaitResult =
	RefreshEvent["status"] | "auth_failure" | "expired" | "stale" | "timeout";

/** The results a refresh event itself carries (no expiry or staleness). */
type PeerEventResult = Extract<
	PeerWaitResult,
	"success" | "failure" | "auth_failure"
>;

type RunWithCrossTabRefreshLockOptions = {
	classifyError?: (error: unknown) => RefreshFailureKind;
};

class PeerRefreshFailedError extends Error {
	constructor() {
		super("peer auth refresh failed");
		this.name = "PeerRefreshFailedError";
	}
}

class PeerRefreshTimedOutError extends Error {
	constructor() {
		super("peer auth refresh timed out");
		this.name = "PeerRefreshTimedOutError";
	}
}

class PeerRefreshAuthFailedError extends Error {
	readonly crossTabRefreshAuthFailure = true;

	constructor() {
		super("peer auth refresh failed");
		this.name = "PeerRefreshAuthFailedError";
	}
}

/**
 * How a peer tab's refresh attempt failed, when `error` carries a cross-tab
 * peer failure: "auth" means the server definitively rejected the shared
 * session and every tab must end it, "transient" means the peer could not
 * produce a result worth reusing (offline, rate limited, wait timed out) and
 * the session must survive. `null` when the error is not a peer failure.
 */
export function peerRefreshFailureKind(
	error: unknown,
): "auth" | "transient" | null {
	if (
		error instanceof PeerRefreshAuthFailedError ||
		(typeof error === "object" &&
			error !== null &&
			"crossTabRefreshAuthFailure" in error &&
			error.crossTabRefreshAuthFailure === true)
	) {
		return "auth";
	}
	if (
		error instanceof PeerRefreshFailedError ||
		error instanceof PeerRefreshTimedOutError
	) {
		return "transient";
	}
	return null;
}

function isRefreshLock(value: unknown): value is RefreshLock {
	if (typeof value !== "object" || value === null) return false;

	const record = value as Record<string, unknown>;
	return (
		typeof record.ownerId === "string" &&
		record.ownerId.length > 0 &&
		typeof record.lockId === "string" &&
		record.lockId.length > 0 &&
		typeof record.expiresAt === "number" &&
		Number.isFinite(record.expiresAt) &&
		(record.updatedAt === undefined ||
			(typeof record.updatedAt === "number" &&
				Number.isFinite(record.updatedAt)))
	);
}

function isRefreshEvent(value: unknown): value is RefreshEvent {
	if (typeof value !== "object" || value === null) return false;

	const record = value as Record<string, unknown>;
	return (
		typeof record.ownerId === "string" &&
		record.ownerId.length > 0 &&
		typeof record.lockId === "string" &&
		record.lockId.length > 0 &&
		(record.status === "success" || record.status === "failure") &&
		(record.failureKind === undefined ||
			record.failureKind === "auth" ||
			record.failureKind === "transient") &&
		(record.fallback === undefined || record.fallback === true) &&
		(record.expiresAt === undefined ||
			(typeof record.expiresAt === "number" &&
				Number.isFinite(record.expiresAt) &&
				record.expiresAt > 0)) &&
		(record.accessReviewRequired === undefined ||
			typeof record.accessReviewRequired === "boolean") &&
		typeof record.createdAt === "number" &&
		Number.isFinite(record.createdAt)
	);
}

function tabId() {
	return (
		globalThis.crypto?.randomUUID?.() ??
		`tab-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
	);
}

function lockId() {
	return (
		globalThis.crypto?.randomUUID?.() ??
		`lock-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
	);
}

const currentTabId = tabId();

function parseJson<T>(value: string | null): T | null {
	if (!value) return null;
	try {
		return JSON.parse(value) as T;
	} catch {
		return null;
	}
}

function readLock(): RefreshLock | null {
	const lock = readJsonStorageItem<unknown>("local", STORAGE_KEYS.refreshLock);
	return isRefreshLock(lock) ? lock : null;
}

function lockIsActive(lock: RefreshLock | null, now = Date.now()) {
	return lock !== null && lock.expiresAt > now;
}

function lockUpdatedAt(lock: RefreshLock): number | undefined {
	return lock.updatedAt;
}

function lockIsLive(lock: RefreshLock | null, now = Date.now()) {
	if (lock === null || !lockIsActive(lock, now)) return false;
	const updatedAt = lockUpdatedAt(lock);
	return updatedAt === undefined || now - updatedAt < REFRESH_LOCK_STALE_MS;
}

function writeLock(lock: RefreshLock) {
	writeJsonStorageItem("local", STORAGE_KEYS.refreshLock, lock);
}

function tryAcquireLock(): RefreshLock | null {
	const now = Date.now();
	const currentLock = readLock();
	if (lockIsLive(currentLock, now) && currentLock?.ownerId !== currentTabId) {
		return null;
	}

	const nextLock: RefreshLock = {
		ownerId: currentTabId,
		lockId: lockId(),
		expiresAt: now + REFRESH_LOCK_TTL_MS,
		updatedAt: now,
	};
	writeLock(nextLock);

	const storedLock = readLock();
	if (
		storedLock?.ownerId === currentTabId &&
		storedLock.lockId === nextLock.lockId
	) {
		return storedLock;
	}
	if (storedLock === null) {
		removeStorageItem("local", STORAGE_KEYS.refreshLock);
	}
	return null;
}

function releaseLock(acquiredLock: RefreshLock) {
	const lock = readLock();
	if (lock?.ownerId === currentTabId && lock.lockId === acquiredLock.lockId) {
		removeStorageItem("local", STORAGE_KEYS.refreshLock);
	}
}

function refreshLockLease(acquiredLock: RefreshLock): RefreshLock | null {
	const lock = readLock();
	if (lock?.ownerId !== currentTabId || lock.lockId !== acquiredLock.lockId) {
		return null;
	}

	const renewedLock = {
		...lock,
		expiresAt: Date.now() + REFRESH_LOCK_TTL_MS,
		updatedAt: Date.now(),
	};
	writeLock(renewedLock);
	return renewedLock;
}

function openRefreshChannel(): BroadcastChannel | null {
	if (
		typeof BroadcastChannel === "undefined" ||
		typeof window === "undefined"
	) {
		return null;
	}

	return new BroadcastChannel(REFRESH_CHANNEL_NAME);
}

function broadcastRefreshEvent(event: RefreshEvent) {
	writeJsonStorageItem("local", STORAGE_KEYS.refreshEvent, event);
	const channel = openRefreshChannel();
	try {
		channel?.postMessage(event);
	} finally {
		channel?.close();
	}
}

function writeRefreshEvent(
	status: RefreshEvent["status"],
	acquiredLock: RefreshLock,
	failureKind?: RefreshFailureKind,
	session?: CrossTabSessionFacts,
) {
	const currentLock = readLock();
	if (
		!currentLock ||
		currentLock.ownerId !== currentTabId ||
		currentLock.lockId !== acquiredLock.lockId
	) {
		return;
	}

	broadcastRefreshEvent({
		ownerId: currentTabId,
		lockId: currentLock.lockId,
		status,
		...(failureKind ? { failureKind } : {}),
		...(session ?? {}),
		createdAt: Date.now(),
	});
}

function eventMatchesPeerLock(event: RefreshEvent, peerLock: RefreshLock) {
	return (
		event.ownerId === peerLock.ownerId &&
		event.ownerId !== currentTabId &&
		event.lockId === peerLock.lockId &&
		Date.now() - event.createdAt <= REFRESH_WAIT_TIMEOUT_MS
	);
}

function eventMatchesFallbackRefresh(
	event: RefreshEvent,
	waitStartedAt: number,
) {
	return (
		event.fallback === true &&
		event.ownerId !== currentTabId &&
		event.createdAt >= waitStartedAt &&
		Date.now() - event.createdAt <= REFRESH_WAIT_TIMEOUT_MS &&
		!lockIsActive(readLock())
	);
}

function getStoredEventForLock(
	peerLock: RefreshLock,
	waitStartedAt: number,
): RefreshEvent | null {
	const event = readJsonStorageItem<unknown>(
		"local",
		STORAGE_KEYS.refreshEvent,
	);
	return isRefreshEvent(event) &&
		(eventMatchesPeerLock(event, peerLock) ||
			eventMatchesFallbackRefresh(event, waitStartedAt))
		? event
		: null;
}

/**
 * What a finished peer refresh resolves with: the result, and the session
 * facts the matched event carried (so the waiter adopts the event it
 * actually received, not a re-read of storage that a later round may have
 * overwritten).
 */
type PeerWaitResolution = {
	status: PeerWaitResult;
	facts?: CrossTabSessionFacts;
};

function resolutionFromEvent(event: RefreshEvent): PeerWaitResolution {
	const facts = sessionFactsFromEvent(event);
	return { status: resultFromRefreshEvent(event), ...(facts ? { facts } : {}) };
}

function resultFromRefreshEvent(event: RefreshEvent): PeerEventResult {
	if (event.status === "failure" && event.failureKind === "auth") {
		return "auth_failure";
	}
	return event.status;
}

/**
 * The session facts a success event carries, or `undefined` when it carries
 * none (an event from a tab predating the members).
 */
function sessionFactsFromEvent(
	event: RefreshEvent,
): CrossTabSessionFacts | undefined {
	const facts: CrossTabSessionFacts = {};
	if (event.expiresAt !== undefined) facts.expiresAt = event.expiresAt;
	if (event.accessReviewRequired !== undefined) {
		facts.accessReviewRequired = event.accessReviewRequired;
	}
	return facts.expiresAt === undefined &&
		facts.accessReviewRequired === undefined
		? undefined
		: facts;
}

/** The adopt outcome a waiter reports for a peer's finished refresh. */
function adoptedResult(session?: CrossTabSessionFacts): CrossTabRefreshOutcome {
	return {
		refreshedLocally: false,
		...(session ? { peerSession: session } : {}),
	};
}

/**
 * The full result of a peer refresh that finished while this tab was waiting
 * (queued for the Web Lock, say), with the session facts the winner
 * broadcast. The winner already settled the shared cookie, so the waiter
 * adopts that result instead of issuing a second refresh: it adopts a
 * success, and it reports a failure as the same typed error the lease
 * waiters get (an auth failure ends in the same state either way). Bounded
 * to results produced during this wait — a stored event from an earlier
 * round, this tab's own event, or a live lease (someone is mid-refresh
 * again) is not reusable evidence.
 */
function peerRefreshResultSince(
	waitStartedAt: number,
): { result: PeerEventResult; peerSession?: CrossTabSessionFacts } | null {
	const event = readJsonStorageItem<unknown>(
		"local",
		STORAGE_KEYS.refreshEvent,
	);
	if (
		!isRefreshEvent(event) ||
		event.ownerId === currentTabId ||
		event.createdAt < waitStartedAt ||
		Date.now() - event.createdAt > REFRESH_WAIT_TIMEOUT_MS ||
		lockIsActive(readLock())
	) {
		return null;
	}
	const peerSession = sessionFactsFromEvent(event);
	return {
		result: resultFromRefreshEvent(event),
		...(peerSession ? { peerSession } : {}),
	};
}

function waitForPeerRefresh(
	peerLock: RefreshLock,
	deadline: number,
	waitStartedAt: number,
) {
	return new Promise<PeerWaitResolution>((resolve) => {
		let settled = false;
		let expiryTimeout: ReturnType<typeof setTimeout> | null = null;
		let staleTimeout: ReturnType<typeof setTimeout> | null = null;
		let timeout: ReturnType<typeof setTimeout> | null = null;
		const channel = openRefreshChannel();

		const cleanup = () => {
			window.removeEventListener("storage", onStorage);
			if (channel) {
				channel.removeEventListener("message", onChannelMessage);
				channel.close();
			}
			if (expiryTimeout !== null) clearTimeout(expiryTimeout);
			if (staleTimeout !== null) clearTimeout(staleTimeout);
			if (timeout !== null) clearTimeout(timeout);
		};

		const finish = (resolution: PeerWaitResolution) => {
			if (settled) return;
			settled = true;
			cleanup();
			resolve(resolution);
		};

		const handleEvent = (event: RefreshEvent | null) => {
			if (
				!event ||
				(!eventMatchesPeerLock(event, peerLock) &&
					!eventMatchesFallbackRefresh(event, waitStartedAt))
			) {
				return;
			}
			finish(resolutionFromEvent(event));
		};

		const scheduleExpiry = (expiresAt: number) => {
			if (expiryTimeout !== null) clearTimeout(expiryTimeout);
			expiryTimeout = setTimeout(
				() => {
					const latestEvent = getStoredEventForLock(peerLock, waitStartedAt);
					if (latestEvent) {
						finish(resolutionFromEvent(latestEvent));
						return;
					}
					finish({ status: "expired" });
				},
				Math.max(0, expiresAt - Date.now()),
			);
		};

		const scheduleStale = (updatedAt: number | undefined) => {
			if (staleTimeout !== null) clearTimeout(staleTimeout);
			if (updatedAt === undefined) return;
			staleTimeout = setTimeout(
				() => {
					const latestEvent = getStoredEventForLock(peerLock, waitStartedAt);
					if (latestEvent) {
						finish(resolutionFromEvent(latestEvent));
						return;
					}
					finish({ status: "stale" });
				},
				Math.max(0, updatedAt + REFRESH_LOCK_STALE_MS - Date.now()),
			);
		};

		function onStorage(event: StorageEvent) {
			if (event.key === STORAGE_KEYS.refreshEvent) {
				const refreshEvent = parseJson<RefreshEvent>(event.newValue);
				handleEvent(isRefreshEvent(refreshEvent) ? refreshEvent : null);
				return;
			}
			if (event.key !== STORAGE_KEYS.refreshLock) {
				return;
			}

			if (event.newValue === null) {
				handleEvent(getStoredEventForLock(peerLock, waitStartedAt));
				finish({ status: "expired" });
				return;
			}

			const updatedLock = parseJson<unknown>(event.newValue);
			if (
				isRefreshLock(updatedLock) &&
				updatedLock.ownerId === peerLock.ownerId &&
				updatedLock.lockId === peerLock.lockId &&
				lockIsActive(updatedLock)
			) {
				scheduleExpiry(updatedLock.expiresAt);
				scheduleStale(lockUpdatedAt(updatedLock));
			}
		}

		function onChannelMessage(event: MessageEvent) {
			handleEvent(isRefreshEvent(event.data) ? event.data : null);
		}

		const latestEvent = getStoredEventForLock(peerLock, waitStartedAt);
		if (latestEvent) {
			finish(resolutionFromEvent(latestEvent));
			return;
		}

		window.addEventListener("storage", onStorage);
		channel?.addEventListener("message", onChannelMessage);
		scheduleExpiry(peerLock.expiresAt);
		scheduleStale(lockUpdatedAt(peerLock));
		timeout = setTimeout(
			() => {
				finish({ status: "timeout" });
			},
			Math.max(0, deadline - Date.now()),
		);
	});
}

async function refreshWithLock(
	initialLock: RefreshLock,
	refresh: RefreshTask,
	options: RunWithCrossTabRefreshLockOptions,
): Promise<CrossTabRefreshOutcome> {
	let currentLock = initialLock;
	const renewalTimer = setInterval(() => {
		const renewedLock = refreshLockLease(currentLock);
		if (renewedLock !== null) {
			currentLock = renewedLock;
		}
	}, REFRESH_LOCK_HEARTBEAT_MS);

	try {
		const session = await refresh();
		writeRefreshEvent("success", currentLock, undefined, session);
		return { refreshedLocally: true };
	} catch (error) {
		writeRefreshEvent(
			"failure",
			currentLock,
			options.classifyError?.(error) ?? "transient",
		);
		throw error;
	} finally {
		clearInterval(renewalTimer);
		releaseLock(currentLock);
	}
}

async function refreshWithoutConfirmedLock(
	refresh: RefreshTask,
	options: RunWithCrossTabRefreshLockOptions,
): Promise<CrossTabRefreshOutcome> {
	const directLockId = lockId();
	try {
		const session = await refresh();
		broadcastRefreshEvent({
			ownerId: currentTabId,
			lockId: directLockId,
			status: "success",
			...(session ?? {}),
			fallback: true,
			createdAt: Date.now(),
		});
		return { refreshedLocally: true };
	} catch (error) {
		broadcastRefreshEvent({
			ownerId: currentTabId,
			lockId: directLockId,
			status: "failure",
			failureKind: options.classifyError?.(error) ?? "transient",
			fallback: true,
			createdAt: Date.now(),
		});
		throw error;
	}
}

async function runWithRefreshLease(
	refresh: RefreshTask,
	options: RunWithCrossTabRefreshLockOptions,
): Promise<CrossTabRefreshOutcome> {
	if (typeof window === "undefined") {
		await refresh();
		return { refreshedLocally: true };
	}

	const deadline = Date.now() + REFRESH_WAIT_TIMEOUT_MS;
	while (Date.now() <= deadline) {
		const waitStartedAt = Date.now();
		const lock = tryAcquireLock();
		if (lock !== null) {
			return refreshWithLock(lock, refresh, options);
		}

		const peerLock = readLock();
		if (peerLock === null || !lockIsLive(peerLock)) {
			const recoveredLock = tryAcquireLock();
			if (recoveredLock !== null) {
				return refreshWithLock(recoveredLock, refresh, options);
			}
			if (!lockIsLive(readLock())) {
				return refreshWithoutConfirmedLock(refresh, options);
			}
			await new Promise((resolve) => setTimeout(resolve, 25));
			continue;
		}

		const peerResult = await waitForPeerRefresh(
			peerLock,
			deadline,
			waitStartedAt,
		);
		if (peerResult.status === "success") {
			return adoptedResult(peerResult.facts);
		}
		if (peerResult.status === "failure") {
			throw new PeerRefreshFailedError();
		}
		if (peerResult.status === "auth_failure") {
			throw new PeerRefreshAuthFailedError();
		}
		if (peerResult.status === "timeout") {
			throw new PeerRefreshTimedOutError();
		}
	}

	throw new PeerRefreshTimedOutError();
}

/** Web Locks provide a real origin-wide mutex where available, including tabs
 * suspended past their lease. The heartbeat lease remains the fallback for
 * older clients, and the backend same-client stale-refresh grace window stays
 * the boundary for the races a best-effort browser lock cannot rule out. */
export async function runWithCrossTabRefreshLock(
	refresh: RefreshTask,
	options: RunWithCrossTabRefreshLockOptions = {},
): Promise<CrossTabRefreshOutcome> {
	if (typeof navigator !== "undefined" && navigator.locks) {
		// Recorded before requesting: a result produced after this moment
		// belongs to a refresh that answered for this tab while it sat in the
		// lock queue.
		const queuedSince = Date.now();
		// The wait deadline must cover queueing for the Web Lock itself: the
		// in-lease deadline below only starts once the lock is granted, so a
		// hung holder would otherwise park every tab here indefinitely.
		// Aborting a still-queued request gives up without refreshing — the
		// holder keeps the lock and this tab keeps its session — and reports
		// the same transient timeout the lease path reports.
		const controller = new AbortController();
		const deadline = setTimeout(
			() => controller.abort(),
			REFRESH_WAIT_TIMEOUT_MS,
		);
		try {
			return await navigator.locks.request(
				STORAGE_KEYS.refreshLock,
				{ signal: controller.signal },
				() => {
					// Queued tabs are granted the lock only after the winner
					// finished and released its lease, so the lease-based result
					// reuse below never sees the winner's event. Check for it
					// first: adopt a success instead of rotating again, and
					// report a failure instead of issuing a redundant refresh
					// (an auth failure ends in the same state through the typed
					// error either way).
					const peerResult = peerRefreshResultSince(queuedSince);
					if (peerResult === null) {
						return runWithRefreshLease(refresh, options);
					}
					if (peerResult.result === "success") {
						return adoptedResult(peerResult.peerSession);
					}
					if (peerResult.result === "failure") {
						return Promise.reject(new PeerRefreshFailedError());
					}
					return Promise.reject(new PeerRefreshAuthFailedError());
				},
			);
		} catch (error) {
			if (
				controller.signal.aborted &&
				error instanceof DOMException &&
				error.name === "AbortError"
			) {
				throw new PeerRefreshTimedOutError();
			}
			throw error;
		} finally {
			clearTimeout(deadline);
		}
	}
	return runWithRefreshLease(refresh, options);
}
