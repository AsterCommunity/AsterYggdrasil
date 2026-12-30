import { beforeEach, describe, expect, it, vi } from "vitest";

const authServiceMock = vi.hoisted(() => ({
	me: vi.fn(),
	login: vi.fn(),
	refresh: vi.fn(),
	confirmPasswordReset: vi.fn(),
	detachMeCache: vi.fn(),
	invalidateMeCache: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
	detachMeCache: (...args: Parameters<typeof authServiceMock.detachMeCache>) =>
		authServiceMock.detachMeCache(...args),
	invalidateMeCache: (
		...args: Parameters<typeof authServiceMock.invalidateMeCache>
	) => authServiceMock.invalidateMeCache(...args),
}));

const fullUser = {
	id: 7,
	username: "steve",
	email: "steve@example.com",
	email_change_pending: false,
	email_standing: "unchecked",
	must_change_password: false,
	operator_scopes: [],
	role: "admin",
	status: "active",
	profile: {
		display_name: null,
		avatar: {
			source: "none",
			url_512: null,
			url_1024: null,
			version: 0,
		},
	},
} as const;

async function loadStore() {
	vi.resetModules();
	return await import("@/stores/authStore");
}

/** A live refresh lease held by another tab, as the lock module stores it. */
function seedPeerRefreshLock() {
	localStorage.setItem(
		"aster-auth-refresh-lock",
		JSON.stringify({
			ownerId: "peer-tab",
			lockId: "peer-lock",
			expiresAt: Date.now() + 10_000,
			updatedAt: Date.now(),
		}),
	);
}

/** The result event another tab broadcast for the lease above. */
function seedPeerRefreshEvent(
	status: "success" | "failure",
	failureKind?: "auth" | "transient",
	extra?: { expiresAt?: number; accessReviewRequired?: boolean },
) {
	localStorage.setItem(
		"aster-auth-refresh-event",
		JSON.stringify({
			ownerId: "peer-tab",
			lockId: "peer-lock",
			status,
			...(failureKind ? { failureKind } : {}),
			...(extra?.expiresAt !== undefined ? { expiresAt: extra.expiresAt } : {}),
			...(extra?.accessReviewRequired !== undefined
				? { accessReviewRequired: extra.accessReviewRequired }
				: {}),
			createdAt: Date.now(),
		}),
	);
}

describe("authStore cross-tab refresh", () => {
	beforeEach(() => {
		localStorage.clear();
		sessionStorage.clear();
		authServiceMock.me.mockReset();
		authServiceMock.login.mockReset();
		authServiceMock.refresh.mockReset();
		authServiceMock.confirmPasswordReset.mockReset();
		authServiceMock.detachMeCache.mockReset();
		authServiceMock.invalidateMeCache.mockReset();
		authServiceMock.me.mockResolvedValue(fullUser);
		authServiceMock.login.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.refresh.mockResolvedValue({ expires_in: 1800 });
	});

	it("adopts a peer tab's finished refresh instead of refreshing again", async () => {
		const { useAuthStore } = await loadStore();
		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockClear();
		authServiceMock.refresh.mockClear();
		authServiceMock.detachMeCache.mockClear();
		authServiceMock.invalidateMeCache.mockClear();
		seedPeerRefreshLock();
		seedPeerRefreshEvent("success");
		authServiceMock.me.mockResolvedValueOnce({
			...fullUser,
			id: 8,
			username: "alex",
		});

		await expect(useAuthStore.getState().refresh()).resolves.toBeUndefined();

		// The peer tab already rotated the shared cookie: this tab only
		// re-reads the identity the rotated cookie belongs to.
		expect(authServiceMock.refresh).not.toHaveBeenCalled();
		expect(authServiceMock.me).toHaveBeenCalledTimes(1);
		// The cached identity and its in-flight read belong to the
		// pre-rotation cookie, so the adopt read must go to the server.
		expect(authServiceMock.detachMeCache).toHaveBeenCalledTimes(1);
		expect(useAuthStore.getState().user?.username).toBe("alex");
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
	});

	it("applies the winner's session facts to the adopted session", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			authServiceMock.confirmPasswordReset.mockResolvedValueOnce({
				session: { expires_in: 3600, status: "access_review_required" },
			});
			await useAuthStore
				.getState()
				.confirmPasswordReset("reset-token", "new-password");
			expect(useAuthStore.getState().accessReviewRequired).toBe(true);

			authServiceMock.me.mockClear();
			authServiceMock.refresh.mockClear();
			authServiceMock.detachMeCache.mockClear();
			authServiceMock.invalidateMeCache.mockClear();
			seedPeerRefreshLock();
			seedPeerRefreshEvent("success", undefined, {
				expiresAt: Date.now() + 1800 * 1000,
				accessReviewRequired: false,
			});
			authServiceMock.me.mockResolvedValueOnce(fullUser);

			await useAuthStore.getState().refresh();

			// The winner's event carries its session facts: the adopted session
			// takes the winner's expiry and access-review state, not this tab's
			// pre-rotation ones.
			const adopted = useAuthStore.getState();
			expect(adopted.accessReviewRequired).toBe(false);
			expect(
				sessionStorage.getItem("asteryggdrasil-auth-access-review"),
			).toBeNull();
			expect(adopted.expiresAt).toBe(Date.now() + 1800 * 1000);
			expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toBe(
				String(Date.now() + 1800 * 1000),
			);
		} finally {
			vi.useRealTimers();
		}
	});

	it("keeps its own session facts when the winner's event carries none", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			authServiceMock.confirmPasswordReset.mockResolvedValueOnce({
				session: { expires_in: 3600, status: "access_review_required" },
			});
			await useAuthStore
				.getState()
				.confirmPasswordReset("reset-token", "new-password");
			const storedExpiry = sessionStorage.getItem(
				"asteryggdrasil-auth-expires-at",
			);

			authServiceMock.me.mockClear();
			authServiceMock.refresh.mockClear();
			seedPeerRefreshLock();
			// An event from a tab predating the session facts: no members.
			seedPeerRefreshEvent("success");
			authServiceMock.me.mockResolvedValueOnce(fullUser);

			await useAuthStore.getState().refresh();

			// Without facts the adopt keeps this tab's own expiry and review
			// state instead of clearing them.
			const adopted = useAuthStore.getState();
			expect(adopted.accessReviewRequired).toBe(true);
			expect(sessionStorage.getItem("asteryggdrasil-auth-access-review")).toBe(
				"1",
			);
			expect(adopted.expiresAt).toBe(Date.now() + 3600 * 1000);
			expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toBe(
				storedExpiry,
			);
		} finally {
			vi.useRealTimers();
		}
	});

	it("keeps the session facts the winner's event does not carry", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			authServiceMock.confirmPasswordReset.mockResolvedValueOnce({
				session: { expires_in: 3600, status: "access_review_required" },
			});
			await useAuthStore
				.getState()
				.confirmPasswordReset("reset-token", "new-password");

			authServiceMock.me.mockClear();
			authServiceMock.refresh.mockClear();

			// The winner's event carries only an expiry: this tab's review
			// flag is not the winner's fact to clear.
			seedPeerRefreshLock();
			seedPeerRefreshEvent("success", undefined, {
				expiresAt: Date.now() + 1800 * 1000,
			});
			authServiceMock.me.mockResolvedValueOnce(fullUser);
			await useAuthStore.getState().refresh();
			expect(useAuthStore.getState().accessReviewRequired).toBe(true);
			expect(sessionStorage.getItem("asteryggdrasil-auth-access-review")).toBe(
				"1",
			);
			expect(useAuthStore.getState().expiresAt).toBe(Date.now() + 1800 * 1000);

			// The next event carries only the review flag: the expiry it omits
			// stays this tab's own.
			authServiceMock.me.mockResolvedValueOnce(fullUser);
			seedPeerRefreshEvent("success", undefined, {
				accessReviewRequired: false,
			});
			await useAuthStore.getState().refresh();
			const adopted = useAuthStore.getState();
			expect(adopted.accessReviewRequired).toBe(false);
			expect(
				sessionStorage.getItem("asteryggdrasil-auth-access-review"),
			).toBeNull();
			expect(adopted.expiresAt).toBe(Date.now() + 1800 * 1000);
			expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toBe(
				String(Date.now() + 1800 * 1000),
			);
		} finally {
			vi.useRealTimers();
		}
	});

	it("broadcasts its session facts with the winner's success event", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			await useAuthStore.getState().login("steve", "password");
			authServiceMock.refresh.mockResolvedValueOnce({
				expires_in: 1800,
				status: "access_review_required",
			});

			await expect(useAuthStore.getState().refresh()).resolves.toBeUndefined();

			// The session facts this tab broadcasts are what an adopting tab
			// applies to its own persisted session state; the expiry goes out
			// as the absolute moment this tab computed.
			expect(
				JSON.parse(localStorage.getItem("aster-auth-refresh-event") ?? "{}"),
			).toMatchObject({
				status: "success",
				expiresAt: Date.now() + 1800 * 1000,
				accessReviewRequired: true,
			});
		} finally {
			vi.useRealTimers();
		}
	});

	it("reads the post-refresh identity only after the cross-tab lock is released", async () => {
		const { useAuthStore } = await loadStore();
		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockClear();
		authServiceMock.me.mockImplementationOnce(async () => {
			// Reading /auth/me under the origin-wide lock lets a 401 token
			// error on it re-enter the refresh chain and deadlock the same
			// lock; by the time the identity read runs, the lease must be gone.
			expect(localStorage.getItem("aster-auth-refresh-lock")).toBeNull();
			return fullUser;
		});

		await expect(useAuthStore.getState().refresh()).resolves.toBeUndefined();
		expect(authServiceMock.me).toHaveBeenCalledTimes(1);
	});

	it("drops the stale identity when the adopted peer session's identity read fails transiently", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			const { ApiError } = await import("@/services/http");
			await useAuthStore.getState().login("steve", "password");
			seedPeerRefreshLock();
			seedPeerRefreshEvent("success");
			const rateLimited = new ApiError("rate_limited", "Too Many Requests", {
				retryable: true,
			});
			authServiceMock.me.mockRejectedValueOnce(rateLimited);
			authServiceMock.me.mockResolvedValue({
				...fullUser,
				id: 8,
				username: "alex",
			});

			await expect(useAuthStore.getState().refresh()).rejects.toBe(rateLimited);

			// The displayed identity may belong to the pre-rotation account:
			// the guards hold in checking until the re-read answers, exactly
			// like the local refresh path.
			const unverified = useAuthStore.getState();
			expect(unverified.user).toBeNull();
			expect(unverified.checking).toBe(true);
			expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();

			// The background re-check adopts the account the rotated cookie
			// belongs to.
			await vi.advanceTimersByTimeAsync(1000);
			expect(useAuthStore.getState().user?.username).toBe("alex");
			expect(useAuthStore.getState().checking).toBe(false);
		} finally {
			vi.useRealTimers();
		}
	});

	it("keeps the session when the peer tab's refresh fails transiently", async () => {
		const { useAuthStore } = await loadStore();
		const { peerRefreshFailureKind } = await import("@/lib/crossTabRefresh");
		await useAuthStore.getState().login("steve", "password");
		seedPeerRefreshLock();
		seedPeerRefreshEvent("failure", "transient");

		await expect(useAuthStore.getState().refresh()).rejects.toSatisfy(
			(error) => peerRefreshFailureKind(error) === "transient",
		);

		const state = useAuthStore.getState();
		expect(state.user?.username).toBe("steve");
		expect(state.isAuthenticated).toBe(true);
		expect(state.checking).toBe(false);
	});

	it("broadcasts the auth classification when the refresh is definitively rejected", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		await useAuthStore.getState().login("steve", "password");

		authServiceMock.refresh.mockRejectedValueOnce(
			new ApiError("auth.token_invalid", "token invalid"),
		);
		await expect(useAuthStore.getState().refresh()).rejects.toBeInstanceOf(
			ApiError,
		);
		expect(
			JSON.parse(localStorage.getItem("aster-auth-refresh-event") ?? "{}"),
		).toMatchObject({ status: "failure", failureKind: "auth" });

		authServiceMock.refresh.mockRejectedValueOnce(
			new ApiError("rate_limited", "Too Many Requests", { retryable: true }),
		);
		await expect(useAuthStore.getState().refresh()).rejects.toBeInstanceOf(
			ApiError,
		);
		expect(
			JSON.parse(localStorage.getItem("aster-auth-refresh-event") ?? "{}"),
		).toMatchObject({ status: "failure", failureKind: "transient" });
	});
});
