import { AxiosError, CanceledError } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setCsrfCookieName } from "@/services/csrf";
import { ApiError, api, downloadFile } from "@/services/http";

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
	});

	async function signedInStore() {
		const { useAuthStore } = await import("@/stores/authStore");
		useAuthStore.setState({
			isAuthenticated: true,
			user: { id: 1, username: "player" } as never,
		});
		return useAuthStore;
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
