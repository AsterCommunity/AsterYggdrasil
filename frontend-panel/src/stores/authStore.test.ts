import { beforeEach, describe, expect, it, vi } from "vitest";

const authServiceMock = vi.hoisted(() => ({
	me: vi.fn(),
	login: vi.fn(),
	register: vi.fn(),
	setup: vi.fn(),
	finishPasskeyLogin: vi.fn(),
	confirmPasswordReset: vi.fn(),
	refresh: vi.fn(),
	logout: vi.fn(),
	updateProfile: vi.fn(),
	setAvatarSource: vi.fn(),
	uploadAvatar: vi.fn(),
	invalidateMeCache: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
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
) {
	localStorage.setItem(
		"aster-auth-refresh-event",
		JSON.stringify({
			ownerId: "peer-tab",
			lockId: "peer-lock",
			status,
			...(failureKind ? { failureKind } : {}),
			createdAt: Date.now(),
		}),
	);
}

describe("authStore persistence", () => {
	beforeEach(() => {
		localStorage.clear();
		sessionStorage.clear();
		authServiceMock.me.mockReset();
		authServiceMock.login.mockReset();
		authServiceMock.register.mockReset();
		authServiceMock.setup.mockReset();
		authServiceMock.finishPasskeyLogin.mockReset();
		authServiceMock.confirmPasswordReset.mockReset();
		authServiceMock.refresh.mockReset();
		authServiceMock.logout.mockReset();
		authServiceMock.updateProfile.mockReset();
		authServiceMock.setAvatarSource.mockReset();
		authServiceMock.uploadAvatar.mockReset();
		authServiceMock.invalidateMeCache.mockReset();
		authServiceMock.me.mockResolvedValue(fullUser);
		authServiceMock.login.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.register.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.setup.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.finishPasskeyLogin.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.refresh.mockResolvedValue({ expires_in: 1800 });
		authServiceMock.logout.mockResolvedValue(undefined);
		authServiceMock.updateProfile.mockResolvedValue(fullUser.profile);
		authServiceMock.setAvatarSource.mockResolvedValue(fullUser.profile);
		authServiceMock.uploadAvatar.mockResolvedValue(fullUser.profile);
	});

	it("drops the previous identity when /auth/me is rate limited after a refresh", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			const { ApiError } = await import("@/services/http");
			await useAuthStore.getState().login("steve", "password");
			expect(useAuthStore.getState().user?.username).toBe("steve");

			// Another tab switched accounts: the refreshed cookie belongs to
			// alex, but the identity read is rate limited.
			const rateLimited = new ApiError("rate_limited", "Too Many Requests", {
				retryable: true,
			});
			authServiceMock.me.mockRejectedValueOnce(rateLimited);
			await expect(useAuthStore.getState().refresh()).rejects.toBe(rateLimited);
			const unverified = useAuthStore.getState();
			expect(unverified.user).toBeNull();
			expect(unverified.isAuthenticated).toBe(false);
			expect(unverified.isAdmin).toBe(false);
			expect(unverified.checking).toBe(true);
			expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();

			// The background re-check keeps retrying transient failures and
			// then adopts the identity the cookie actually belongs to.
			authServiceMock.me.mockRejectedValueOnce(rateLimited);
			authServiceMock.me.mockResolvedValueOnce({
				...fullUser,
				id: 8,
				username: "alex",
			});
			await vi.advanceTimersByTimeAsync(1000);
			expect(useAuthStore.getState().user).toBeNull();
			expect(useAuthStore.getState().checking).toBe(true);
			await vi.advanceTimersByTimeAsync(2000);
			const verified = useAuthStore.getState();
			expect(verified.user?.username).toBe("alex");
			expect(verified.checking).toBe(false);
			expect(verified.isAuthStale).toBe(false);
		} finally {
			vi.useRealTimers();
		}
	});

	it("ends the session when the post-refresh re-check gets a definitive answer", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			const { ApiError } = await import("@/services/http");
			await useAuthStore.getState().login("steve", "password");
			authServiceMock.me.mockRejectedValueOnce(
				new ApiError("rate_limited", "Too Many Requests", { retryable: true }),
			);
			await expect(useAuthStore.getState().refresh()).rejects.toBeInstanceOf(
				ApiError,
			);
			authServiceMock.me.mockRejectedValueOnce(
				new ApiError("auth.token_invalid", "token invalid"),
			);
			await vi.advanceTimersByTimeAsync(1000);
			const state = useAuthStore.getState();
			expect(state.user).toBeNull();
			expect(state.checking).toBe(false);
			expect(state.isAuthenticated).toBe(false);
		} finally {
			vi.useRealTimers();
		}
	});

	it("never lets a stale identity re-check overwrite a later sign-out or sign-in", async () => {
		vi.useFakeTimers();
		try {
			const { useAuthStore } = await loadStore();
			const { ApiError } = await import("@/services/http");
			await useAuthStore.getState().login("steve", "password");
			const rateLimited = new ApiError("rate_limited", "Too Many Requests", {
				retryable: true,
			});
			authServiceMock.me.mockRejectedValueOnce(rateLimited);
			await expect(useAuthStore.getState().refresh()).rejects.toBe(rateLimited);

			// The user signs out before the re-check fires.
			useAuthStore.getState().clear();
			authServiceMock.me.mockResolvedValue({ ...fullUser, username: "alex" });
			await vi.advanceTimersByTimeAsync(60_000);
			expect(useAuthStore.getState().user).toBeNull();
			expect(useAuthStore.getState().checking).toBe(false);

			// A new sign-in while another re-check is pending is not replaced.
			authServiceMock.me.mockRejectedValueOnce(rateLimited);
			await expect(useAuthStore.getState().refresh()).rejects.toBe(rateLimited);
			authServiceMock.me.mockResolvedValue(fullUser);
			await useAuthStore.getState().login("steve", "password");
			authServiceMock.me.mockResolvedValue({ ...fullUser, username: "alex" });
			await vi.advanceTimersByTimeAsync(60_000);
			expect(useAuthStore.getState().user?.username).toBe("steve");
		} finally {
			vi.useRealTimers();
		}
	});

	it("drops a refreshUser response that arrives after the session switched", async () => {
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");

		// The identity read stays in flight while another sign-in switches
		// the session to a different account.
		let resolveStaleIdentity: (user: typeof fullUser) => void = () => {};
		authServiceMock.me.mockImplementationOnce(
			() =>
				new Promise<typeof fullUser>((resolve) => {
					resolveStaleIdentity = resolve;
				}),
		);
		const refreshPromise = useAuthStore.getState().refreshUser();

		authServiceMock.me.mockResolvedValueOnce({
			...fullUser,
			id: 8,
			username: "alex",
		});
		await useAuthStore.getState().login("alex", "password");
		expect(useAuthStore.getState().user?.username).toBe("alex");

		// The late answer was read under the old session, so it must not
		// replace the newer one.
		resolveStaleIdentity(fullUser);
		await refreshPromise;

		expect(useAuthStore.getState().user?.username).toBe("alex");
		expect(useAuthStore.getState().user?.id).toBe(8);
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"alex",
		);
	});

	it("applies the refreshUser response when the session has not changed", async () => {
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockResolvedValueOnce({
			...fullUser,
			id: 8,
			username: "alex",
		});

		await useAuthStore.getState().refreshUser();

		expect(useAuthStore.getState().user?.username).toBe("alex");
		expect(useAuthStore.getState().user?.id).toBe(8);
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"alex",
		);
	});

	it("keeps the current identity when the refresh itself is rate limited", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockClear();
		authServiceMock.refresh.mockRejectedValueOnce(
			new ApiError("rate_limited", "Too Many Requests", { retryable: true }),
		);

		await expect(useAuthStore.getState().refresh()).rejects.toBeInstanceOf(
			ApiError,
		);
		const state = useAuthStore.getState();
		expect(state.user?.username).toBe("steve");
		expect(state.isAuthenticated).toBe(true);
		expect(state.checking).toBe(false);
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(localStorage.getItem("asteryggdrasil-cached-user")).not.toBeNull();
	});

	it("adopts a peer tab's finished refresh instead of refreshing again", async () => {
		const { useAuthStore } = await loadStore();
		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockClear();
		authServiceMock.refresh.mockClear();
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
		expect(authServiceMock.invalidateMeCache).toHaveBeenCalledTimes(1);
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
			authServiceMock.invalidateMeCache.mockClear();
			seedPeerRefreshLock();
			localStorage.setItem(
				"aster-auth-refresh-event",
				JSON.stringify({
					ownerId: "peer-tab",
					lockId: "peer-lock",
					status: "success",
					expiresIn: 1800,
					accessReviewRequired: false,
					createdAt: Date.now(),
				}),
			);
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

	it("persists only non-sensitive display fields after login", async () => {
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");

		const raw = localStorage.getItem("asteryggdrasil-cached-user");
		expect(raw).not.toBeNull();
		expect(JSON.parse(raw ?? "{}")).toEqual({
			email: "steve@example.com",
			email_change_pending: false,
			email_standing: "unchecked",
			id: 7,
			must_change_password: false,
			operator_scopes: [],
			username: "steve",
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
		});
		expect(raw).not.toContain("access");
		expect(raw).not.toContain("refresh");
		expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toMatch(
			/^\d+$/,
		);
	});

	it("migrates legacy cached users by stripping sensitive fields", async () => {
		localStorage.setItem(
			"asteryggdrasil-user",
			JSON.stringify({
				...fullUser,
				access_token: "plain-access-token",
				refresh_token: "plain-refresh-token",
			}),
		);

		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState().user).toMatchObject({
			id: 7,
			username: "steve",
			role: "admin",
			status: "active",
			email: "steve@example.com",
			must_change_password: false,
			profile: {
				display_name: null,
				avatar: {
					source: "none",
					url_512: null,
					url_1024: null,
					version: 0,
				},
			},
		});
		expect(localStorage.getItem("asteryggdrasil-user")).toBeNull();
		const raw = localStorage.getItem("asteryggdrasil-cached-user");
		expect(raw).not.toContain("plain-access-token");
		expect(raw).not.toContain("plain-refresh-token");
	});

	it("drops malformed cached users during startup", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: "not-a-number",
				username: "steve",
				role: "admin",
				status: "active",
			}),
		);

		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState().user).toBeNull();
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();
	});

	it("drops expired session expiry values during startup", async () => {
		sessionStorage.setItem("asteryggdrasil-auth-expires-at", "1");

		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState().expiresAt).toBeNull();
		expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toBeNull();
	});

	it("starts without cached auth when storage reads fail", async () => {
		const getItemSpy = vi
			.spyOn(Storage.prototype, "getItem")
			.mockImplementation(() => {
				throw new Error("storage reads blocked");
			});

		try {
			const { useAuthStore } = await loadStore();

			expect(useAuthStore.getState().user).toBeNull();
			expect(useAuthStore.getState().expiresAt).toBeNull();
		} finally {
			getItemSpy.mockRestore();
		}
	});

	it("keeps the in-memory session usable when storage writes fail", async () => {
		const setItemSpy = vi
			.spyOn(Storage.prototype, "setItem")
			.mockImplementation(() => {
				throw new Error("storage writes blocked");
			});
		const removeItemSpy = vi
			.spyOn(Storage.prototype, "removeItem")
			.mockImplementation(() => {
				throw new Error("storage removes blocked");
			});

		try {
			const { useAuthStore } = await loadStore();

			await useAuthStore.getState().login("steve", "password");

			expect(useAuthStore.getState().user).toEqual(fullUser);
			expect(useAuthStore.getState().isAuthenticated).toBe(true);
			expect(useAuthStore.getState().expiresAt).toEqual(expect.any(Number));
		} finally {
			setItemSpy.mockRestore();
			removeItemSpy.mockRestore();
		}
	});

	it("keeps cached auth stale when session hydration hits a network error", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: 7,
				username: "steve",
				role: "admin",
				status: "active",
				profile: fullUser.profile,
			}),
		);
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValue(
			new ApiError("network_error", "Network error", { retryable: true }),
		);

		await useAuthStore.getState().bootstrap();

		expect(useAuthStore.getState()).toMatchObject({
			checking: false,
			error: "Network error",
			errorCode: "network_error",
			isAdmin: true,
			isAuthenticated: true,
			isAuthStale: true,
			user: {
				id: 7,
				username: "steve",
			},
		});
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"steve",
		);
	});

	it("keeps network errors distinct from unauthenticated state without cached auth", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValue(
			new ApiError("network_error", "Network error", { retryable: true }),
		);

		await useAuthStore.getState().bootstrap();

		expect(useAuthStore.getState()).toMatchObject({
			checking: false,
			error: "Network error",
			errorCode: "network_error",
			isAuthenticated: false,
			// Without a cached user there is no session to fall back on, so
			// booting offline is the honest state instead of a stale session.
			isAuthStale: false,
			bootOffline: true,
			user: null,
		});
	});

	it("drops the boot-offline flag when a later hydration succeeds", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValueOnce(
			new ApiError("network_error", "Network error", { retryable: true }),
		);

		await useAuthStore.getState().bootstrap();
		expect(useAuthStore.getState().bootOffline).toBe(true);

		await useAuthStore.getState().bootstrap();
		expect(useAuthStore.getState()).toMatchObject({
			bootOffline: false,
			isAuthenticated: true,
			isAuthStale: false,
		});
	});

	it("marks boot offline when the public session check cannot reach the server without a cached user", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValue(
			new ApiError("network_error", "Network error", { retryable: true }),
		);

		await useAuthStore.getState().bootstrap();

		expect(useAuthStore.getState()).toMatchObject({
			bootOffline: true,
			isAuthStale: false,
			isAuthenticated: false,
		});
	});

	it("clears boot offline after a successful login", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValueOnce(
			new ApiError("network_error", "Network error", { retryable: true }),
		);
		await useAuthStore.getState().bootstrap();
		expect(useAuthStore.getState().bootOffline).toBe(true);

		await useAuthStore.getState().login("steve", "password");

		expect(useAuthStore.getState().bootOffline).toBe(false);
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
	});

	it("checks public sessions without keeping public pages in a blocking state", async () => {
		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState()).toMatchObject({
			checking: true,
			isAuthenticated: false,
			user: null,
		});

		await useAuthStore.getState().bootstrap();

		expect(authServiceMock.me).toHaveBeenCalledTimes(1);
		expect(useAuthStore.getState()).toMatchObject({
			checking: false,
			isAuthenticated: true,
			user: fullUser,
		});
	});

	it("clears cached auth when session hydration returns a real auth failure", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: 7,
				username: "steve",
				role: "admin",
				status: "active",
				profile: fullUser.profile,
			}),
		);
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");
		authServiceMock.me.mockRejectedValue(
			new ApiError("auth.token_invalid", "token invalid"),
		);

		await useAuthStore.getState().bootstrap();

		expect(useAuthStore.getState()).toMatchObject({
			checking: false,
			error: "token invalid",
			errorCode: "auth.token_invalid",
			isAuthenticated: false,
			isAuthStale: false,
			bootOffline: false,
			user: null,
		});
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();
	});

	it("clears cached user, expiry, and legacy token keys on logout", async () => {
		localStorage.setItem("asteryggdrasil-access-token", "legacy-access");
		localStorage.setItem("asteryggdrasil-refresh-token", "legacy-refresh");
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");
		await useAuthStore.getState().logout();

		expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();
		expect(localStorage.getItem("asteryggdrasil-access-token")).toBeNull();
		expect(localStorage.getItem("asteryggdrasil-refresh-token")).toBeNull();
		expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toBeNull();
		expect(useAuthStore.getState().isAuthenticated).toBe(false);
	});

	it("clears the local session even when logout fails with a CSRF rejection", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");

		await useAuthStore.getState().login("steve", "password");
		authServiceMock.logout.mockRejectedValueOnce(
			new ApiError("auth.csrf_missing", "missing CSRF header"),
		);

		await expect(useAuthStore.getState().logout()).rejects.toMatchObject({
			code: "auth.csrf_missing",
		});

		expect(useAuthStore.getState()).toMatchObject({
			isAuthenticated: false,
			user: null,
		});
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();
	});

	it("clears the local session even when logout fails with a network error", async () => {
		const { useAuthStore } = await loadStore();
		const { ApiError } = await import("@/services/http");

		await useAuthStore.getState().login("steve", "password");
		authServiceMock.logout.mockRejectedValueOnce(
			new ApiError("network_error", "Network error"),
		);

		await expect(useAuthStore.getState().logout()).rejects.toMatchObject({
			code: "network_error",
		});

		expect(useAuthStore.getState()).toMatchObject({
			isAuthenticated: false,
			user: null,
		});
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toBeNull();
	});

	it("persists the authenticated user after passkey login", async () => {
		const { useAuthStore } = await loadStore();
		const credential = { id: "credential-1" };

		await useAuthStore.getState().loginWithPasskey("flow-1", credential);

		expect(authServiceMock.finishPasskeyLogin).toHaveBeenCalledWith(
			"flow-1",
			credential,
		);
		expect(authServiceMock.me).toHaveBeenCalled();
		expect(useAuthStore.getState().user).toEqual(fullUser);
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"steve",
		);
		expect(sessionStorage.getItem("asteryggdrasil-auth-expires-at")).toMatch(
			/^\d+$/,
		);
	});

	it("updates the current user profile without reloading /auth/me", async () => {
		const { useAuthStore } = await loadStore();
		const nextProfile = {
			display_name: "Builder Steve",
			avatar: {
				source: "upload",
				url_512: "/auth/profile/avatar/512?v=4",
				url_1024: "/auth/profile/avatar/1024?v=4",
				version: 4,
			},
		} as const;
		authServiceMock.updateProfile.mockResolvedValue(nextProfile);

		await useAuthStore.getState().login("steve", "password");
		authServiceMock.me.mockClear();
		await useAuthStore.getState().updateProfile({
			display_name: "Builder Steve",
		});

		expect(authServiceMock.updateProfile).toHaveBeenCalledWith({
			display_name: "Builder Steve",
		});
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(useAuthStore.getState().user?.profile).toEqual(nextProfile);
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"Builder Steve",
		);
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"/auth/profile/avatar/512?v=4",
		);
	});

	it("syncs current account fields after an admin self-update", async () => {
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");
		useAuthStore.getState().syncCurrentUserFromAdminUser({
			created_at: "2026-06-15T00:00:00.000Z",
			email: "builder@example.com",
			email_standing: "unchecked",
			email_verified_at: null,
			id: fullUser.id,
			profile: {
				display_name: "Builder",
				avatar: {
					source: "upload",
					url_512: "/auth/profile/avatar/512?v=5",
					url_1024: "/auth/profile/avatar/1024?v=5",
					version: 5,
				},
			},
			profile_count: 1,
			must_change_password: false,
			operator_scopes: [],
			role: "admin",
			session_version: 3,
			status: "active",
			updated_at: "2026-06-15T00:01:00.000Z",
			username: "builder",
		});

		expect(useAuthStore.getState().user).toMatchObject({
			id: fullUser.id,
			email: "builder@example.com",
			username: "builder",
			profile: {
				display_name: "Builder",
				avatar: {
					url_512: "/auth/profile/avatar/512?v=5",
				},
			},
		});
		expect(localStorage.getItem("asteryggdrasil-cached-user")).toContain(
			"builder",
		);
	});

	it("derives scoped operator access from the current user", async () => {
		authServiceMock.me.mockResolvedValue({
			...fullUser,
			role: "operator",
			operator_scopes: [
				"com.astercosm.yggdrasil.permission.admin.texture_library",
			],
		});
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");

		expect(useAuthStore.getState()).toMatchObject({
			isAdmin: false,
			isOperator: true,
			canAccessAdminShell: true,
			operatorScopes: [
				"com.astercosm.yggdrasil.permission.admin.texture_library",
			],
		});
		expect(
			useAuthStore
				.getState()
				.hasPermissionId(
					"com.astercosm.yggdrasil.permission.admin.texture_library",
				),
		).toBe(true);
		expect(
			useAuthStore
				.getState()
				.hasPermissionId("com.astercosm.yggdrasil.permission.admin.users"),
		).toBe(false);
	});

	it("drops unknown operator scopes from cached users", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: 7,
				username: "steve",
				role: "operator",
				status: "active",
				operator_scopes: [
					"com.astercosm.yggdrasil.permission.admin.texture_library",
					"not_real",
				],
				profile: fullUser.profile,
			}),
		);

		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState().operatorScopes).toEqual([
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		]);
		expect(useAuthStore.getState().canAccessAdminShell).toBe(true);
	});

	it("upgrades legacy short-name scopes from cached users", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: 7,
				username: "steve",
				role: "operator",
				status: "active",
				operator_scopes: ["texture_library", "audit"],
				profile: fullUser.profile,
			}),
		);

		const { useAuthStore } = await loadStore();

		expect(useAuthStore.getState().operatorScopes).toEqual([
			"com.astercosm.yggdrasil.permission.admin.texture_library",
			"com.astercosm.yggdrasil.permission.admin.audit",
		]);
		expect(useAuthStore.getState().canAccessAdminShell).toBe(true);
	});

	it("ignores admin updates for other users", async () => {
		const { useAuthStore } = await loadStore();

		await useAuthStore.getState().login("steve", "password");
		useAuthStore.getState().syncCurrentUserFromAdminUser({
			created_at: "2026-06-15T00:00:00.000Z",
			email: "other@example.com",
			email_standing: "unchecked",
			email_verified_at: null,
			id: 99,
			must_change_password: false,
			operator_scopes: [],
			profile: fullUser.profile,
			profile_count: 0,
			role: "user",
			session_version: 1,
			status: "active",
			updated_at: "2026-06-15T00:01:00.000Z",
			username: "other",
		});

		expect(useAuthStore.getState().user).toEqual(fullUser);
	});
});
