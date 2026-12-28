import { AxiosError, CanceledError } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setCsrfCookieName } from "@/services/csrf";
import {
	ApiError,
	api,
	downloadFile,
	formatUnknownError,
} from "@/services/http";

const originalAdapter = api.client.defaults.adapter;

describe("http transport errors", () => {
	afterEach(() => {
		api.client.defaults.adapter = originalAdapter;
	});

	it("normalizes axios network failures without a response", async () => {
		api.client.defaults.adapter = () =>
			Promise.reject(new AxiosError("Network Error", "ERR_NETWORK"));

		await expect(api.get("/offline")).rejects.toMatchObject({
			code: "network_error",
			message: "Network error",
			retryable: true,
		});
		await expect(api.get("/offline")).rejects.toBeInstanceOf(ApiError);
	});

	it("carries the seconds of a rate limit's Retry-After", async () => {
		const rateLimited = (headers: Record<string, string>) => () =>
			Promise.reject(
				new AxiosError("failed", "ERR_BAD_REQUEST", undefined, null, {
					config: { headers: {} } as never,
					data: { code: "rate_limited", msg: "Too Many Requests" },
					headers,
					status: 429,
					statusText: "",
				}),
			);

		api.client.defaults.adapter = rateLimited({ "retry-after": "12" });
		await expect(api.post("/auth/reverify")).rejects.toMatchObject({
			code: "rate_limited",
			retryAfterSeconds: 12,
		});

		api.client.defaults.adapter = rateLimited({
			"retry-after": "Wed, 21 Oct 2026 07:28:00 GMT",
		});
		const dated = await api.post("/auth/reverify").catch((error) => error);
		expect(dated).toBeInstanceOf(ApiError);
		expect(dated.retryAfterSeconds).toBeUndefined();
	});

	it("normalizes request timeouts before generic network failures", async () => {
		api.client.defaults.adapter = () =>
			Promise.reject(
				new AxiosError("timeout of 15000ms exceeded", "ECONNABORTED"),
			);

		await expect(api.get("/slow")).rejects.toMatchObject({
			code: "request_timeout",
			message: "Request timed out",
			retryable: true,
		});
	});

	it("does not rewrite user-canceled requests as network failures", async () => {
		api.client.defaults.adapter = () =>
			Promise.reject(new CanceledError("canceled by test"));

		await expect(api.get("/cancelled")).rejects.toMatchObject({
			code: "ERR_CANCELED",
			message: "canceled by test",
		});
	});

	it("keeps backend envelope errors as backend error codes", async () => {
		api.client.defaults.adapter = () =>
			Promise.resolve({
				config: {},
				data: {
					code: "auth.token_invalid",
					msg: "token invalid",
				},
				headers: {},
				status: 401,
				statusText: "Unauthorized",
			});

		await expect(api.get("/auth/me")).rejects.toMatchObject({
			code: "auth.token_invalid",
			message: "token invalid",
		});
	});

	it("does not classify unknown backend envelope codes as ApiError", async () => {
		api.client.defaults.adapter = () =>
			Promise.reject(
				new AxiosError("failed", "ERR_BAD_RESPONSE", undefined, null, {
					config: { headers: {} } as never,
					data: { code: "remote.dynamic", msg: "denied" },
					headers: {},
					status: 400,
					statusText: "",
				}),
			);

		const error = await api.get("/unknown").catch((caught) => caught);
		expect(error).not.toBeInstanceOf(ApiError);
	});

	it("keeps formatUnknownError as the raw message fallback", () => {
		expect(
			formatUnknownError(
				new ApiError("auth.credentials_failed", "invalid credentials"),
			),
		).toBe("invalid credentials");
		expect(formatUnknownError(new Error("boom"))).toBe("boom");
		expect(formatUnknownError("plain text")).toBe("plain text");
		expect(formatUnknownError(null)).toBe("Request failed");
	});
});

describe("csrf header attachment", () => {
	afterEach(() => {
		setCsrfCookieName(null);
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie =
			"ygg-csrf=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/";
	});

	it("attaches the csrf header on unsafe methods", async () => {
		setCsrfCookieName("ygg-csrf");
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie = "ygg-csrf=csrf-token-abc; path=/";
		let capturedHeader: string | null = null;
		api.client.defaults.adapter = (config) => {
			const headers = config.headers;
			capturedHeader =
				headers && typeof headers.get === "function"
					? (headers.get("X-CSRF-Token") as string | null)
					: null;
			return Promise.resolve({
				config,
				data: { code: "success", msg: "", data: null },
				headers: {},
				status: 200,
				statusText: "OK",
			});
		};

		await api.post("/guarded");

		expect(capturedHeader).toBe("csrf-token-abc");
	});
});

describe("token refresh failures", () => {
	afterEach(() => {
		api.client.defaults.adapter = originalAdapter;
		localStorage.removeItem("aster-auth-refresh-lock");
		localStorage.removeItem("aster-auth-refresh-event");
	});

	async function signedInStore() {
		const { useAuthStore } = await import("@/stores/authStore");
		useAuthStore.setState({
			isAuthenticated: true,
			user: { id: 1, username: "player" } as never,
		});
		return useAuthStore;
	}

	/** A live refresh lease and its broadcast result, held by another tab. */
	function seedPeerRefresh(
		status: "success" | "failure",
		failureKind?: "auth" | "transient",
	) {
		localStorage.setItem(
			"aster-auth-refresh-lock",
			JSON.stringify({
				ownerId: "peer-tab",
				lockId: "peer-lock",
				expiresAt: Date.now() + 10_000,
				updatedAt: Date.now(),
			}),
		);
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

	function respond(refreshStatus: number, refreshBody: object) {
		api.client.defaults.adapter = (config) => {
			const refresh = (config.url ?? "").endsWith("/auth/refresh");
			return Promise.reject(
				new AxiosError("failed", "ERR_BAD_RESPONSE", config, null, {
					config,
					data: refresh
						? refreshBody
						: { code: "auth.token_expired", msg: "token expired" },
					headers: {},
					status: refresh ? refreshStatus : 401,
					statusText: "",
				}),
			);
		};
	}

	it("keeps the session when the refresh is rate limited", async () => {
		const store = await signedInStore();
		respond(429, {
			code: "rate_limited",
			msg: "Too Many Requests, retry after 1s",
			error: { retryable: true },
		});

		await expect(api.get("/auth/me")).rejects.toMatchObject({
			code: "rate_limited",
		});
		expect(store.getState().isAuthenticated).toBe(true);
	});

	it("ends the session when the server rejects the refresh token", async () => {
		const store = await signedInStore();
		respond(401, { code: "auth.token_invalid", msg: "token invalid" });

		await expect(api.get("/auth/me")).rejects.toMatchObject({
			code: "auth.token_invalid",
		});
		expect(store.getState().isAuthenticated).toBe(false);
	});

	it("keeps the session when another tab's refresh failed transiently", async () => {
		const store = await signedInStore();
		seedPeerRefresh("failure", "transient");
		let refreshReached = false;
		api.client.defaults.adapter = (config) => {
			const refresh = (config.url ?? "").endsWith("/auth/refresh");
			if (refresh) refreshReached = true;
			return Promise.reject(
				new AxiosError("failed", "ERR_BAD_RESPONSE", config, null, {
					config,
					data: refresh
						? { code: "rate_limited", msg: "Too Many Requests" }
						: { code: "auth.token_expired", msg: "token expired" },
					headers: {},
					status: refresh ? 429 : 401,
					statusText: "",
				}),
			);
		};

		// The peer's transient failure stands in for this tab's refresh: the
		// cookie is untouched, so the session survives and the caller gets a
		// retryable transport error instead of its own definitive 401.
		await expect(api.get("/auth/me")).rejects.toMatchObject({
			code: "network_error",
			retryable: true,
		});
		expect(refreshReached).toBe(false);
		expect(store.getState().isAuthenticated).toBe(true);
	});

	it("keeps the boot session when the refresh loses to a peer's transient failure", async () => {
		localStorage.setItem(
			"asteryggdrasil-cached-user",
			JSON.stringify({
				id: 1,
				username: "player",
				role: "user",
				status: "active",
			}),
		);
		const store = await signedInStore();
		seedPeerRefresh("failure", "transient");
		api.client.defaults.adapter = (config) => {
			const refresh = (config.url ?? "").endsWith("/auth/refresh");
			return Promise.reject(
				new AxiosError("failed", "ERR_BAD_RESPONSE", config, null, {
					config,
					data: refresh
						? { code: "rate_limited", msg: "Too Many Requests" }
						: { code: "auth.token_expired", msg: "token expired" },
					headers: {},
					status: refresh ? 429 : 401,
					statusText: "",
				}),
			);
		};

		// At boot a 401 hydrates the session: the refresh losing to a peer's
		// transient failure must not read as a definitive rejection and clear
		// the valid refresh cookie's session.
		await store.getState().bootstrap();

		const state = store.getState();
		expect(state.isAuthenticated).toBe(true);
		expect(state.isAuthStale).toBe(true);
		expect(state.errorCode).toBe("network_error");
		expect(localStorage.getItem("asteryggdrasil-cached-user")).not.toBeNull();
	});

	it("ends the session when another tab's refresh was definitively rejected", async () => {
		const store = await signedInStore();
		seedPeerRefresh("failure", "auth");
		respond(401, { code: "auth.token_invalid", msg: "token invalid" });

		await expect(api.get("/auth/me")).rejects.toMatchObject({
			code: "auth.token_expired",
		});
		expect(store.getState().isAuthenticated).toBe(false);
	});

	it("adopts another tab's successful refresh and retries the request", async () => {
		const store = await signedInStore();
		seedPeerRefresh("success");
		let guardedRequests = 0;
		api.client.defaults.adapter = (config) => {
			if ((config.url ?? "").endsWith("/auth/refresh")) {
				return Promise.reject(
					new AxiosError("refresh reached", "ERR_BAD_RESPONSE", config, null, {
						config,
						data: { code: "internal_server_error", msg: "must not refresh" },
						headers: {},
						status: 500,
						statusText: "",
					}),
				);
			}
			if ((config.url ?? "").endsWith("/auth/me")) {
				guardedRequests += 1;
				if (guardedRequests === 1) {
					return Promise.reject(
						new AxiosError("failed", "ERR_BAD_RESPONSE", config, null, {
							config,
							data: { code: "auth.token_expired", msg: "token expired" },
							headers: {},
							status: 401,
							statusText: "",
						}),
					);
				}
			}
			return Promise.resolve({
				config,
				data: { code: "success", msg: "", data: { id: 1 } },
				headers: {},
				status: 200,
				statusText: "",
			});
		};

		await expect(api.get("/auth/me")).resolves.toMatchObject({ id: 1 });

		// The peer tab's refresh answered for this one: no second refresh went
		// out. The identity re-read and the retried request are the only
		// follow-up traffic.
		expect(guardedRequests).toBe(3);
		expect(store.getState().isAuthenticated).toBe(true);
	});
});

describe("file downloads", () => {
	afterEach(() => {
		api.client.defaults.adapter = originalAdapter;
		vi.restoreAllMocks();
	});

	async function downloadedName(contentDisposition: string | undefined) {
		api.client.defaults.adapter = (config) =>
			Promise.resolve({
				config,
				data: new Blob(["id\r\n"]),
				headers:
					contentDisposition === undefined
						? {}
						: { "content-disposition": contentDisposition },
				status: 200,
				statusText: "OK",
			});
		URL.createObjectURL = vi.fn(() => "blob:export");
		URL.revokeObjectURL = vi.fn();
		const names: string[] = [];
		vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
			this: HTMLAnchorElement,
		) {
			names.push(this.download);
		});

		await downloadFile("/admin/audit-logs/export", "fallback.csv");

		expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:export");
		return names;
	}

	it("saves the file under the name the response gives", async () => {
		expect(
			await downloadedName('attachment; filename="asteryggdrasil-audit.csv"'),
		).toEqual(["asteryggdrasil-audit.csv"]);
	});

	it("falls back to the given name without one", async () => {
		expect(await downloadedName(undefined)).toEqual(["fallback.csv"]);
	});
});
