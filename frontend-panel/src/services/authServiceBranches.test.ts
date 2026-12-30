import { beforeEach, describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";
import {
	createAuthSession,
	createAuthUser,
	createPasskey,
} from "@/test/fixtures";

const apiMock = vi.hoisted(() => ({
	deleteRequest: vi.fn(),
	get: vi.fn(),
	patch: vi.fn(),
	post: vi.fn(),
	put: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		api: {
			delete: apiMock.deleteRequest,
			get: apiMock.get,
			patch: apiMock.patch,
			post: apiMock.post,
			put: apiMock.put,
		},
	};
});

beforeEach(() => {
	apiMock.deleteRequest.mockReset();
	apiMock.get.mockReset();
	apiMock.patch.mockReset();
	apiMock.post.mockReset();
	apiMock.put.mockReset();
	vi.resetModules();
});

async function loadAuthService() {
	return await import("./authService");
}

function meAnswer(overrides: Record<string, unknown> = {}) {
	const now = new Date("2026-06-15T00:00:00.000Z");
	return {
		...createAuthUser(),
		now: now.toISOString(),
		recent_until: new Date(now.getTime() + 300_000).toISOString(),
		...overrides,
	};
}

function sessionPage(items = [createAuthSession()]) {
	return { items, limit: 50, next_cursor: null, total: items.length };
}

function passkeyPage(items = [createPasskey()]) {
	return { items, limit: 20, next_cursor: null, total: items.length };
}

describe("authService request contracts", () => {
	it("sends setup, registration, activation and invitation requests", async () => {
		apiMock.post.mockResolvedValue({ expires_in: 900 });
		apiMock.get.mockResolvedValue({
			email: "invitee@example.com",
			expires_at: "2026-06-25T00:00:00Z",
		});
		const { authService } = await loadAuthService();

		await authService.setup({
			email: "admin@example.com",
			password: "secret-password",
			username: "admin",
		});
		await authService.register({
			email: "new@example.com",
			password: "secret-password",
			username: "newbie",
		});
		await authService.resendRegisterActivation("new@example.com");
		await authService.activateAccount({ token: "activation-token" });
		await expect(
			authService.verifyInvitation("token with/slash"),
		).resolves.toBeDefined();
		await authService.acceptInvitation("token with/slash", {
			password: "secret-password",
		});

		expect(apiMock.post).toHaveBeenNthCalledWith(1, "/auth/setup", {
			email: "admin@example.com",
			password: "secret-password",
			username: "admin",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(2, "/auth/register", {
			email: "new@example.com",
			password: "secret-password",
			username: "newbie",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(3, "/auth/register/resend", {
			identifier: "new@example.com",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(4, "/auth/register/activate", {
			token: "activation-token",
		});
		expect(apiMock.get).toHaveBeenCalledWith(
			"/auth/invitations/token%20with%2Fslash",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			5,
			"/auth/invitations/token%20with%2Fslash/accept",
			{ password: "secret-password" },
		);
	});

	it("sends password reset and email change requests", async () => {
		apiMock.post.mockResolvedValue({});
		apiMock.get.mockResolvedValue("keeps_credentials");
		apiMock.deleteRequest.mockResolvedValue({});
		const { authService } = await loadAuthService();

		await authService.requestPasswordReset({ email: "user@example.com" });
		await expect(authService.previewPasswordReset("reset token")).resolves.toBe(
			"keeps_credentials",
		);
		await authService.confirmPasswordReset({
			password: "new-password",
			token: "reset-token",
		});
		await authService.requestEmailChange({ new_email: "next@example.com" });
		await authService.resendEmailChange();
		await authService.cancelEmailChange();
		await authService.confirmEmailChange("email-token");

		expect(apiMock.post).toHaveBeenNthCalledWith(
			1,
			"/auth/password/reset/request",
			{ email: "user@example.com" },
		);
		expect(apiMock.get).toHaveBeenCalledWith(
			"/auth/password/reset/preview?token=reset+token",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			2,
			"/auth/password/reset/confirm",
			{ password: "new-password", token: "reset-token" },
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(3, "/auth/email/change", {
			new_email: "next@example.com",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(
			4,
			"/auth/email/change/resend",
		);
		expect(apiMock.deleteRequest).toHaveBeenCalledWith("/auth/email/change");
		expect(apiMock.post).toHaveBeenNthCalledWith(
			5,
			"/auth/email/change/confirm",
			{ token: "email-token" },
		);
	});

	it("sends session security and reverification requests", async () => {
		apiMock.get.mockResolvedValue({ initialized: true });
		apiMock.post.mockResolvedValue({});
		apiMock.put.mockResolvedValue({ expires_in: 900 });
		const { authService } = await loadAuthService();

		await expect(authService.check()).resolves.toEqual({ initialized: true });
		await authService.captchaPolicy();
		await authService.issueCaptcha();
		await authService.changePassword({
			current_password: "old-password",
			new_password: "new-password",
		});
		await authService.finishAccessReview();
		await authService.logout();
		await authService.reverify("my-password");
		await authService.startPasskeyReverify();
		await authService.finishPasskeyReverify("flow-1", { id: "credential-1" });

		expect(apiMock.get).toHaveBeenNthCalledWith(1, "/auth/check");
		expect(apiMock.get).toHaveBeenNthCalledWith(2, "/auth/captcha/policy");
		expect(apiMock.post).toHaveBeenNthCalledWith(1, "/auth/captcha");
		expect(apiMock.put).toHaveBeenCalledWith("/auth/password", {
			current_password: "old-password",
			new_password: "new-password",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(
			2,
			"/auth/access-review/finish",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(3, "/auth/logout");
		expect(apiMock.post).toHaveBeenNthCalledWith(4, "/auth/reverify", {
			password: "my-password",
		});
		expect(apiMock.post).toHaveBeenNthCalledWith(
			5,
			"/auth/reverify/passkey/start",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			6,
			"/auth/reverify/passkey/finish",
			{ credential: { id: "credential-1" }, flow_id: "flow-1" },
		);
	});

	it("lists paginated sessions and passkeys with cursor filters and signals", async () => {
		apiMock.get.mockResolvedValue(sessionPage());
		const { authService } = await loadAuthService();
		const controller = new AbortController();

		await authService.sessionsPage();
		await authService.sessionsPage(
			{
				after_id: "session-9",
				after_last_seen_at: "2026-06-15T00:00:00Z",
				limit: 25,
			},
			controller.signal,
		);
		await authService.listPasskeysPage();
		await authService.listPasskeysPage(
			{
				after_created_at: "2026-06-14T00:00:00Z",
				after_id: 4,
				limit: 10,
			},
			controller.signal,
		);

		expect(apiMock.get).toHaveBeenNthCalledWith(1, "/auth/sessions");
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/auth/sessions?limit=25&after_last_seen_at=2026-06-15T00%3A00%3A00Z&after_id=session-9",
			{ signal: controller.signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(3, "/auth/passkeys");
		expect(apiMock.get).toHaveBeenNthCalledWith(
			4,
			"/auth/passkeys?limit=10&after_created_at=2026-06-14T00%3A00%3A00Z&after_id=4",
			{ signal: controller.signal },
		);
	});

	it("uses the default empty passkey login request body", async () => {
		apiMock.post.mockResolvedValue({ flow_id: "flow-1" });
		const { authService } = await loadAuthService();

		await authService.startPasskeyLogin();

		expect(apiMock.post).toHaveBeenCalledWith("/auth/passkeys/login/start", {});
	});
});

describe("authService cache boundaries", () => {
	it("refresh clears the cached account but keeps cached sessions", async () => {
		const session = createAuthSession();
		apiMock.get.mockResolvedValueOnce(meAnswer()).mockResolvedValueOnce({
			items: [session],
			limit: 50,
			total: 1,
		});
		apiMock.post.mockResolvedValueOnce({ expires_in: 900 });
		apiMock.get.mockResolvedValueOnce(meAnswer({ username: "refreshed" }));
		const { authService } = await loadAuthService();

		await authService.me();
		await authService.sessions();
		await authService.refresh();

		await expect(authService.sessions()).resolves.toEqual([session]);
		await expect(authService.me()).resolves.toMatchObject({
			username: "refreshed",
		});
		expect(apiMock.get).toHaveBeenCalledTimes(3);
	});

	it("confirming an email change drops the cached account", async () => {
		apiMock.get.mockResolvedValueOnce(meAnswer());
		apiMock.post.mockResolvedValueOnce({ email: "next@example.com" });
		apiMock.get.mockResolvedValueOnce(meAnswer({ email: "next@example.com" }));
		const { authService } = await loadAuthService();

		await authService.me();
		await authService.confirmEmailChange("token");
		await expect(authService.me()).resolves.toMatchObject({
			email: "next@example.com",
		});
		expect(apiMock.get).toHaveBeenCalledTimes(2);
	});

	it("invalidates cached passkeys when a mutation runs against an empty cache", async () => {
		apiMock.patch.mockResolvedValueOnce(createPasskey({ id: 7 }));
		apiMock.get.mockResolvedValueOnce(
			passkeyPage([createPasskey({ id: 7, name: "Desk" })]),
		);
		const { authService } = await loadAuthService();

		await authService.renamePasskey(7, { name: "Desk" });
		await expect(authService.listPasskeys()).resolves.toEqual([
			createPasskey({ id: 7, name: "Desk" }),
		]);
		expect(apiMock.get).toHaveBeenCalledTimes(1);
	});

	it("keeps the cached passkeys when a delete request fails", async () => {
		apiMock.get.mockResolvedValueOnce(passkeyPage());
		apiMock.deleteRequest.mockRejectedValueOnce(new Error("delete failed"));
		const { authService } = await loadAuthService();

		await authService.listPasskeys();
		await expect(authService.deletePasskey(1)).rejects.toThrow("delete failed");
		await expect(authService.listPasskeys()).resolves.toEqual([
			createPasskey(),
		]);
		expect(apiMock.get).toHaveBeenCalledTimes(1);
	});

	it("evicts a failed account read so the next call retries", async () => {
		apiMock.get.mockRejectedValueOnce(new Error("network down"));
		apiMock.get.mockResolvedValueOnce(meAnswer());
		const { authService } = await loadAuthService();

		await expect(authService.me()).rejects.toThrow("network down");
		await expect(authService.me()).resolves.toMatchObject({
			username: "alex",
		});
		expect(apiMock.get).toHaveBeenCalledTimes(2);
	});

	it("rejects already-aborted reads without starting a request", async () => {
		const controller = new AbortController();
		controller.abort();
		const { authService } = await loadAuthService();

		const signal = controller.signal;
		await expect(authService.me({ signal })).rejects.toMatchObject({
			name: "AbortError",
		});
		await expect(authService.sessions({ signal })).rejects.toMatchObject({
			name: "AbortError",
		});
		await expect(authService.listPasskeys({ signal })).rejects.toMatchObject({
			name: "AbortError",
		});
		expect(apiMock.get).not.toHaveBeenCalled();
	});

	it("aborts the underlying account request when the consumer leaves", async () => {
		const gate = deferred<ReturnType<typeof meAnswer>>();
		let requestSignal: AbortSignal | undefined;
		apiMock.get.mockImplementation(
			(_url: string, config?: { signal?: AbortSignal }) => {
				requestSignal = config?.signal;
				return gate.promise;
			},
		);
		const { authService } = await loadAuthService();
		const controller = new AbortController();

		const pending = authService.me({ signal: controller.signal });
		controller.abort();

		await expect(pending).rejects.toMatchObject({ name: "AbortError" });
		expect(requestSignal?.aborted).toBe(true);

		apiMock.get.mockResolvedValueOnce(meAnswer());
		await expect(authService.me()).resolves.toMatchObject({ id: 7 });
		expect(apiMock.get).toHaveBeenCalledTimes(2);
	});

	it("drops an answer that arrives after the request was aborted", async () => {
		const controller = new AbortController();
		apiMock.get.mockImplementation(() => {
			queueMicrotask(() => controller.abort());
			return Promise.resolve(meAnswer());
		});
		const { authService } = await loadAuthService();

		await expect(
			authService.me({ signal: controller.signal }),
		).rejects.toMatchObject({ name: "AbortError" });
	});
});
