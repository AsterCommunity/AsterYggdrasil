import { withQuery } from "@/lib/query";
import { forgetRecentSignIn, recordRecentSignIn } from "@/lib/recentSignIn";
import { ResourceCache } from "@/lib/resourceCache";
import type {
	ActivateAccountRequest,
	AuthSessionInfo,
	AuthSessionPage,
	AuthSessionQuery,
	AuthTokenResponse,
	AuthUserInfo,
	CaptchaChallengeResponse,
	ChangePasswordRequest,
	CheckResp,
	CurrentUserInfo,
	EmailChangeConfirmed,
	EmailChangeRequested,
	LoginRequest,
	OperationData,
	OperationPath,
	OperationRequestBody,
	PasskeyInfo,
	PasskeyLoginStartRequest,
	PasskeyLoginStartResponse,
	PasskeyPage,
	PasskeyQuery,
	PasskeyRegisterFinishRequest,
	PasskeyRegisterStartRequest,
	PasskeyRegisterStartResponse,
	PasskeyReverifyStartResponse,
	PasswordResetConfirmRequest,
	PasswordResetPreview,
	PasswordResetRequest,
	PatchPasskeyRequest,
	PublicCaptchaPolicyResponse,
	PublicUserInvitationInfo,
	RegisterRequest,
	RegisterResponse,
	RequestEmailChangeRequest,
	RevokeOtherAuthSessionsResponse,
	SetupRequest,
	UpdateAvatarSourceRequest,
	UpdateProfileRequest,
	UserProfileInfo,
} from "@/types/api";
import { api } from "./http";

type RevokeAuthSessionPath = OperationPath<"revoke_auth_session">;

type CachedRequestOptions = {
	force?: boolean;
	signal?: AbortSignal;
};

export type { PasskeyInfo };

// Session-scoped caches: never persisted; invalidated explicitly when the
// session or a profile/passkey mutation changes what they describe.
const authCaches = {
	me: new ResourceCache<AuthUserInfo>({
		maxEntries: 8,
		ttlMs: Number.POSITIVE_INFINITY,
	}),
	passkeys: new ResourceCache<PasskeyInfo[]>({
		maxEntries: 8,
		ttlMs: Number.POSITIVE_INFINITY,
	}),
	sessions: new ResourceCache<AuthSessionInfo[]>({
		maxEntries: 8,
		ttlMs: Number.POSITIVE_INFINITY,
	}),
};

function abortError() {
	return new DOMException("Aborted", "AbortError");
}

function cloneProfile(profile: UserProfileInfo): UserProfileInfo {
	return {
		...profile,
		avatar: { ...profile.avatar },
	};
}

function cloneUser(user: AuthUserInfo): AuthUserInfo {
	return {
		...user,
		profile: user.profile ? cloneProfile(user.profile) : user.profile,
	};
}

function cloneSessions(sessions: AuthSessionInfo[]) {
	return sessions.map((session) => ({ ...session }));
}

function clonePasskeys(passkeys: PasskeyInfo[]) {
	return passkeys.map((passkey) => ({ ...passkey }));
}

export function invalidateMeCache() {
	authCaches.me.invalidate("me");
}

/**
 * Drops the cached identity without aborting an in-flight `/auth/me`. The HTTP
 * interceptor refreshes the token because that very request got a 401; aborting
 * it here would reject the caller (boot bootstrap) before the refresh lands.
 */
export function detachMeCache() {
	authCaches.me.invalidate("me", { abortInFlight: false });
}

export function invalidateSessionsCache() {
	authCaches.sessions.invalidate("sessions");
}

export function invalidatePasskeysCache() {
	authCaches.passkeys.invalidate("passkeys");
}

export function invalidateAuthServiceCaches() {
	// The session may change hands: its recent window goes with it. A profile edit only drops the
	// cached account, and keeps the window.
	forgetRecentSignIn();
	invalidateMeCache();
	invalidateSessionsCache();
	invalidatePasskeysCache();
}

function me(options: CachedRequestOptions = {}) {
	const { force = false, signal } = options;
	return authCaches.me
		.load(
			"me",
			async (requestSignal) => {
				const answer = await api.get<CurrentUserInfo>("/auth/me", {
					signal: requestSignal,
				});
				if (requestSignal.aborted) throw abortError();
				// The recent window is the session's, measured as it arrives; only the account is cached.
				const { now, recent_until, ...user } = answer;
				recordRecentSignIn({ now, recent_until });
				return cloneUser(user);
			},
			{ force, signal },
		)
		.then(cloneUser);
}

function sessions(options: CachedRequestOptions = {}) {
	const { force = false, signal } = options;
	return authCaches.sessions
		.load(
			"sessions",
			async (requestSignal) => {
				const page = await api.get<AuthSessionPage>(
					withQuery("/auth/sessions", { limit: 50 }),
					{ signal: requestSignal },
				);
				if (requestSignal.aborted) throw abortError();
				return cloneSessions(page.items);
			},
			{ force, signal },
		)
		.then(cloneSessions);
}

function sessionsPage(params: AuthSessionQuery = {}, signal?: AbortSignal) {
	const url = withQuery("/auth/sessions", {
		limit: params.limit,
		after_last_seen_at: params.after_last_seen_at,
		after_id: params.after_id,
	});
	return signal
		? api.get<AuthSessionPage>(url, { signal })
		: api.get<AuthSessionPage>(url);
}

function listPasskeys(options: CachedRequestOptions = {}) {
	const { force = false, signal } = options;
	return authCaches.passkeys
		.load(
			"passkeys",
			async (requestSignal) => {
				const page = await api.get<PasskeyPage>(
					withQuery("/auth/passkeys", { limit: 20 }),
					{ signal: requestSignal },
				);
				if (requestSignal.aborted) throw abortError();
				return clonePasskeys(page.items);
			},
			{ force, signal },
		)
		.then(clonePasskeys);
}

function listPasskeysPage(params: PasskeyQuery = {}, signal?: AbortSignal) {
	const url = withQuery("/auth/passkeys", {
		limit: params.limit,
		after_created_at: params.after_created_at,
		after_id: params.after_id,
	});
	return signal
		? api.get<PasskeyPage>(url, { signal })
		: api.get<PasskeyPage>(url);
}

function updateCachedPasskeys(
	updater: (current: PasskeyInfo[]) => PasskeyInfo[],
) {
	if (!authCaches.passkeys.update("passkeys", updater)) {
		invalidatePasskeysCache();
	}
}

function upsertCachedPasskey(passkey: PasskeyInfo) {
	updateCachedPasskeys((current) => [
		{ ...passkey },
		...current.filter((item) => item.id !== passkey.id),
	]);
}

function replaceCachedPasskey(passkey: PasskeyInfo) {
	updateCachedPasskeys((current) =>
		current.map((item) => (item.id === passkey.id ? { ...passkey } : item)),
	);
}

function removeCachedPasskey(id: number) {
	updateCachedPasskeys((current) => current.filter((item) => item.id !== id));
}

export const authService = {
	check: () => api.get<CheckResp>("/auth/check"),
	captchaPolicy: () =>
		api.get<PublicCaptchaPolicyResponse>("/auth/captcha/policy"),
	issueCaptcha: () => api.post<CaptchaChallengeResponse>("/auth/captcha"),
	setup: async (data: SetupRequest) => {
		invalidateAuthServiceCaches();
		return api.post<
			AuthTokenResponse,
			OperationRequestBody<"setup_first_admin">
		>("/auth/setup", data);
	},
	register: async (data: RegisterRequest) => {
		invalidateAuthServiceCaches();
		return api.post<RegisterResponse, OperationRequestBody<"register">>(
			"/auth/register",
			data,
		);
	},
	resendRegisterActivation: (identifier: string) =>
		api.post<void, OperationRequestBody<"resend_register_activation">>(
			"/auth/register/resend",
			{ identifier },
		),
	activateAccount: async (data: ActivateAccountRequest) => {
		invalidateAuthServiceCaches();
		return api.post<AuthTokenResponse, ActivateAccountRequest>(
			"/auth/register/activate",
			data,
		);
	},
	requestPasswordReset: (data: PasswordResetRequest) =>
		api.post<
			OperationData<"request_password_reset">,
			OperationRequestBody<"request_password_reset">
		>("/auth/password/reset/request", data),
	previewPasswordReset: (token: string) =>
		api.get<PasswordResetPreview>(
			withQuery("/auth/password/reset/preview", { token }),
		),
	confirmPasswordReset: (data: PasswordResetConfirmRequest) =>
		api.post<
			OperationData<"confirm_password_reset">,
			OperationRequestBody<"confirm_password_reset">
		>("/auth/password/reset/confirm", data),
	verifyInvitation: (token: string) =>
		api.get<PublicUserInvitationInfo>(
			`/auth/invitations/${encodeURIComponent(token)}`,
		),
	acceptInvitation: (
		token: string,
		data: OperationRequestBody<"accept_user_invitation">,
	) => {
		invalidateAuthServiceCaches();
		return api.post<
			AuthUserInfo,
			OperationRequestBody<"accept_user_invitation">
		>(`/auth/invitations/${encodeURIComponent(token)}/accept`, data);
	},
	login: async (data: LoginRequest) => {
		invalidateAuthServiceCaches();
		return api.post<AuthTokenResponse, OperationRequestBody<"login">>(
			"/auth/login",
			data,
		);
	},
	refresh: async () => {
		detachMeCache();
		return api.post<AuthTokenResponse>("/auth/refresh");
	},
	changePassword: async (data: ChangePasswordRequest) => {
		invalidateAuthServiceCaches();
		return api.put<AuthTokenResponse, ChangePasswordRequest>(
			"/auth/password",
			data,
		);
	},
	finishAccessReview: async () => {
		invalidateAuthServiceCaches();
		return api.post<AuthTokenResponse>("/auth/access-review/finish");
	},
	logout: async () => {
		invalidateAuthServiceCaches();
		return api.post<void>("/auth/logout");
	},
	reverify: (password: string) =>
		api.post<void, OperationRequestBody<"reverify_with_password">>(
			"/auth/reverify",
			{
				password,
			},
		),
	startPasskeyReverify: () =>
		api.post<PasskeyReverifyStartResponse>("/auth/reverify/passkey/start"),
	finishPasskeyReverify: (flowId: string, credential: unknown) =>
		api.post<void, OperationRequestBody<"finish_passkey_reverify">>(
			"/auth/reverify/passkey/finish",
			{ flow_id: flowId, credential },
		),
	me,
	requestEmailChange: (data: RequestEmailChangeRequest) =>
		api.post<
			EmailChangeRequested,
			OperationRequestBody<"request_email_change">
		>("/auth/email/change", data),
	resendEmailChange: () =>
		api.post<EmailChangeRequested>("/auth/email/change/resend"),
	cancelEmailChange: () =>
		api.delete<OperationData<"cancel_email_change">>("/auth/email/change"),
	confirmEmailChange: async (token: string) => {
		const answer = await api.post<
			EmailChangeConfirmed,
			OperationRequestBody<"confirm_email_change">
		>("/auth/email/change/confirm", { token });
		invalidateMeCache();
		return answer;
	},
	updateProfile: async (data: UpdateProfileRequest) => {
		const profile = await api.patch<UserProfileInfo, UpdateProfileRequest>(
			"/auth/profile",
			data,
		);
		invalidateMeCache();
		return profile;
	},
	setAvatarSource: async (data: UpdateAvatarSourceRequest) => {
		const profile = await api.put<UserProfileInfo, UpdateAvatarSourceRequest>(
			"/auth/profile/avatar/source",
			data,
		);
		invalidateMeCache();
		return profile;
	},
	uploadAvatar: async (file: File) => {
		const formData = new FormData();
		formData.append("file", file);
		const profile = await api.post<UserProfileInfo, FormData>(
			"/auth/profile/avatar/upload",
			formData,
		);
		invalidateMeCache();
		return profile;
	},
	sessions,
	sessionsPage,
	revokeSession: async (id: RevokeAuthSessionPath["id"]) => {
		await api.delete<void>(`/auth/sessions/${id}`);
		invalidateSessionsCache();
	},
	revokeOtherSessions: async () => {
		const response = await api.delete<RevokeOtherAuthSessionsResponse>(
			"/auth/sessions/others",
		);
		invalidateSessionsCache();
		return response;
	},
	listPasskeys,
	listPasskeysPage,
	startPasskeyRegistration: (data: PasskeyRegisterStartRequest) =>
		api.post<PasskeyRegisterStartResponse, PasskeyRegisterStartRequest>(
			"/auth/passkeys/register/start",
			data,
		),
	finishPasskeyRegistration: async (
		flowId: string,
		credential: unknown,
		name?: string | null,
	) => {
		const passkey = await api.post<PasskeyInfo, PasskeyRegisterFinishRequest>(
			"/auth/passkeys/register/finish",
			{
				flow_id: flowId,
				credential,
				name,
			},
		);
		upsertCachedPasskey(passkey);
		return passkey;
	},
	renamePasskey: async (id: number, data: PatchPasskeyRequest) => {
		const passkey = await api.patch<PasskeyInfo, PatchPasskeyRequest>(
			`/auth/passkeys/${id}`,
			data,
		);
		replaceCachedPasskey(passkey);
		return passkey;
	},
	deletePasskey: async (id: number) => {
		await api.delete<void>(`/auth/passkeys/${id}`);
		removeCachedPasskey(id);
	},
	startPasskeyLogin: (data: PasskeyLoginStartRequest = {}) =>
		api.post<PasskeyLoginStartResponse, PasskeyLoginStartRequest>(
			"/auth/passkeys/login/start",
			data,
		),
	finishPasskeyLogin: async (flowId: string, credential: unknown) => {
		invalidateAuthServiceCaches();
		return api.post<
			AuthTokenResponse,
			{ flow_id: string; credential: unknown }
		>("/auth/passkeys/login/finish", { flow_id: flowId, credential });
	},
};
