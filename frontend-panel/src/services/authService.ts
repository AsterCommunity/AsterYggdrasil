import { withQuery } from "@/lib/query";
import { forgetRecentSignIn, recordRecentSignIn } from "@/lib/recentSignIn";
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
};

export type { PasskeyInfo };

let cachedMe: AuthUserInfo | null = null;
let pendingMeRequest: Promise<AuthUserInfo> | null = null;
let meCacheSerial = 0;

let cachedSessions: AuthSessionInfo[] | null = null;
let pendingSessionsRequest: Promise<AuthSessionInfo[]> | null = null;
let sessionsCacheSerial = 0;

let cachedPasskeys: PasskeyInfo[] | null = null;
let pendingPasskeysRequest: Promise<PasskeyInfo[]> | null = null;
let passkeysCacheSerial = 0;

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

function primeMeCache(user: AuthUserInfo) {
	cachedMe = cloneUser(user);
}

function primeSessionsCache(sessions: AuthSessionInfo[]) {
	cachedSessions = cloneSessions(sessions);
}

function primePasskeysCache(passkeys: PasskeyInfo[]) {
	cachedPasskeys = clonePasskeys(passkeys);
}

export function invalidateMeCache() {
	cachedMe = null;
	pendingMeRequest = null;
	meCacheSerial += 1;
}

export function invalidateSessionsCache() {
	cachedSessions = null;
	pendingSessionsRequest = null;
	sessionsCacheSerial += 1;
}

export function invalidatePasskeysCache() {
	cachedPasskeys = null;
	pendingPasskeysRequest = null;
	passkeysCacheSerial += 1;
}

export function invalidateAuthServiceCaches() {
	// The session may change hands: its recent window goes with it. A profile edit only drops the
	// cached account, and keeps the window.
	forgetRecentSignIn();
	invalidateMeCache();
	invalidateSessionsCache();
	invalidatePasskeysCache();
}

function me(options?: CachedRequestOptions) {
	const force = options?.force ?? false;
	if (!force && cachedMe !== null) {
		return Promise.resolve(cloneUser(cachedMe));
	}
	if (!force && pendingMeRequest !== null) {
		return pendingMeRequest.then(cloneUser);
	}

	const requestSerial = ++meCacheSerial;
	const request = api
		.get<CurrentUserInfo>("/auth/me")
		.then((answer) => {
			// The recent window is the session's, measured as it arrives; only the account is cached.
			const { now, recent_until, ...user } = answer;
			if (requestSerial === meCacheSerial) {
				recordRecentSignIn({ now, recent_until });
				primeMeCache(user);
			}
			return cloneUser(user);
		})
		.finally(() => {
			if (pendingMeRequest === request) {
				pendingMeRequest = null;
			}
		});
	pendingMeRequest = request;
	return request.then(cloneUser);
}

function sessions(options?: CachedRequestOptions) {
	const force = options?.force ?? false;
	if (!force && cachedSessions !== null) {
		return Promise.resolve(cloneSessions(cachedSessions));
	}
	if (!force && pendingSessionsRequest !== null) {
		return pendingSessionsRequest.then(cloneSessions);
	}

	const requestSerial = ++sessionsCacheSerial;
	const request = api
		.get<AuthSessionPage>(withQuery("/auth/sessions", { limit: 50 }))
		.then((page) => {
			const nextSessions = page.items;
			if (requestSerial === sessionsCacheSerial) {
				primeSessionsCache(nextSessions);
			}
			return cloneSessions(nextSessions);
		})
		.finally(() => {
			if (pendingSessionsRequest === request) {
				pendingSessionsRequest = null;
			}
		});
	pendingSessionsRequest = request;
	return request.then(cloneSessions);
}

function sessionsPage(params: AuthSessionQuery = {}) {
	return api.get<AuthSessionPage>(
		withQuery("/auth/sessions", {
			limit: params.limit,
			after_last_seen_at: params.after_last_seen_at,
			after_id: params.after_id,
		}),
	);
}

function listPasskeys(options?: CachedRequestOptions) {
	const force = options?.force ?? false;
	if (!force && cachedPasskeys !== null) {
		return Promise.resolve(clonePasskeys(cachedPasskeys));
	}
	if (!force && pendingPasskeysRequest !== null) {
		return pendingPasskeysRequest.then(clonePasskeys);
	}

	const requestSerial = ++passkeysCacheSerial;
	const request = api
		.get<PasskeyPage>(withQuery("/auth/passkeys", { limit: 20 }))
		.then((page) => {
			const passkeys = page.items;
			if (requestSerial === passkeysCacheSerial) {
				primePasskeysCache(passkeys);
			}
			return clonePasskeys(passkeys);
		})
		.finally(() => {
			if (pendingPasskeysRequest === request) {
				pendingPasskeysRequest = null;
			}
		});
	pendingPasskeysRequest = request;
	return request.then(clonePasskeys);
}

function listPasskeysPage(params: PasskeyQuery = {}) {
	return api.get<PasskeyPage>(
		withQuery("/auth/passkeys", {
			limit: params.limit,
			after_created_at: params.after_created_at,
			after_id: params.after_id,
		}),
	);
}

function upsertCachedPasskey(passkey: PasskeyInfo) {
	pendingPasskeysRequest = null;
	passkeysCacheSerial += 1;
	if (cachedPasskeys === null) return;
	cachedPasskeys = [
		{ ...passkey },
		...cachedPasskeys.filter((item) => item.id !== passkey.id),
	];
}

function replaceCachedPasskey(passkey: PasskeyInfo) {
	pendingPasskeysRequest = null;
	passkeysCacheSerial += 1;
	if (cachedPasskeys === null) return;
	cachedPasskeys = cachedPasskeys.map((item) =>
		item.id === passkey.id ? { ...passkey } : item,
	);
}

function removeCachedPasskey(id: number) {
	pendingPasskeysRequest = null;
	passkeysCacheSerial += 1;
	if (cachedPasskeys === null) return;
	cachedPasskeys = cachedPasskeys.filter((item) => item.id !== id);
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
		invalidateMeCache();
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
