import { create } from "zustand";
import { getApiErrorMessage } from "@/hooks/useApiError";
import {
	type CrossTabSessionFacts,
	runWithCrossTabRefreshLock,
} from "@/lib/crossTabRefresh";
import {
	firstAdminPathForScopes,
	LEGACY_OPERATOR_SCOPE_IDS,
	OPERATOR_SCOPES,
} from "@/lib/operatorScopes";
import {
	readStorageItem,
	removeStorageItem,
	STORAGE_KEYS,
	writeJsonStorageItem,
	writeStorageItem,
} from "@/lib/storage";
import { authService, invalidateMeCache } from "@/services/authService";
import { externalAuthService } from "@/services/externalAuthService";
import {
	type ApiClientErrorCode,
	ApiError,
	isApiConnectionError,
	isTokenAuthError,
	isTransientApiFailure,
} from "@/services/http";
import type {
	AdminUserInfo,
	AuthTokenResponse,
	AuthUserInfo,
	ExternalAuthMailStepConfirmResponse,
	PermissionId,
	RegisterResponse,
	UpdateAvatarSourceRequest,
	UpdateProfileRequest,
	UserEmailStanding,
	UserProfileInfo,
} from "@/types/api";

const EMAIL_STANDINGS: readonly UserEmailStanding[] = [
	"awaiting_activation",
	"unchecked",
	"assumed",
	"proven",
];

type CachedAuthUser = Pick<
	AuthUserInfo,
	| "email"
	| "email_change_pending"
	| "email_standing"
	| "has_password"
	| "id"
	| "must_change_password"
	| "operator_scopes"
	| "profile"
	| "role"
	| "status"
	| "username"
>;

type AuthState = {
	user: AuthUserInfo | null;
	checking: boolean;
	error: string | null;
	errorCode: ApiClientErrorCode | null;
	expiresAt: number | null;
	isAuthStale: boolean;
	// The server could not be reached at boot and no cached user exists, so
	// there is no session to fall back on; the guards render the dedicated
	// unreachable-server state instead of the misleading stale-session one.
	bootOffline: boolean;
	isAuthenticated: boolean;
	/**
	 * The session is restricted to reviewing the account's access (after a password reset)
	 * until the review is finished; the token responses say so, and the flag lives as long as
	 * the browser session.
	 */
	accessReviewRequired: boolean;
	isAdmin: boolean;
	isOperator: boolean;
	operatorScopes: PermissionId[];
	canAccessAdminShell: boolean;
	hasPermissionId: (scope: PermissionId) => boolean;
	/**
	 * Single shared session recovery: resolves /auth/me once per in-flight
	 * window and commits the authenticated or degraded state. Guards and the
	 * public shell read the store; only boot and explicit retries call this.
	 */
	bootstrap: () => Promise<void>;
	setup: (
		username: string,
		email: string,
		password: string,
		publicSiteUrl?: string,
	) => Promise<void>;
	register: (
		username: string,
		email: string,
		password: string,
		captcha?: CaptchaSubmission,
	) => Promise<RegisterResponse>;
	login: (
		identifier: string,
		password: string,
		captcha?: CaptchaSubmission,
	) => Promise<void>;
	/** Activates a self-registered account with its mailed link and signs it in. */
	activateAccount: (token: string, password: string) => Promise<void>;
	/** `currentPassword` is omitted when the account has no password yet (a first password). */
	changePassword: (
		currentPassword: string | undefined,
		newPassword: string,
	) => Promise<void>;
	/**
	 * Sets the new password with a reset link. Resolves `true` when the reset signed the
	 * account in (restricted to the access review), `false` when it may sign in later.
	 */
	confirmPasswordReset: (
		token: string,
		newPassword: string,
	) => Promise<boolean>;
	/** Finishes the access review: every other session ends, this one goes on in full. */
	finishAccessReview: () => Promise<void>;
	acceptInvitation: (
		token: string,
		username: string,
		password: string,
		captcha?: CaptchaSubmission,
	) => Promise<AuthUserInfo>;
	loginWithPasskey: (flowId: string, credential: unknown) => Promise<void>;
	/**
	 * Confirms an external sign-in's mail step with its mailed link. When the
	 * answer is a sign-in (its response set the session cookies), the store
	 * takes the session.
	 */
	confirmExternalMailStep: (
		pending: string,
		token: string,
	) => Promise<ExternalAuthMailStepConfirmResponse>;
	refreshUser: () => Promise<void>;
	/** Re-reads `/auth/me` so quota usage stays in sync after profile or texture changes. */
	refreshQuotas: () => Promise<void>;
	updateProfile: (data: UpdateProfileRequest) => Promise<UserProfileInfo>;
	setAvatarSource: (
		data: UpdateAvatarSourceRequest,
	) => Promise<UserProfileInfo>;
	uploadAvatar: (file: File) => Promise<UserProfileInfo>;
	syncCurrentUserFromAdminUser: (user: AdminUserInfo) => void;
	refresh: () => Promise<void>;
	logout: () => Promise<void>;
	clear: () => void;
};

type CaptchaSubmission = {
	challengeId: string;
	answer: string;
};

let inFlightBootstrap: Promise<void> | null = null;

function defaultUserProfile(): UserProfileInfo {
	return {
		display_name: null,
		avatar: {
			source: "none",
			url_1024: null,
			url_512: null,
			version: 0,
		},
	};
}

function sanitizeCachedUser(value: unknown): CachedAuthUser | null {
	if (!value || typeof value !== "object") return null;
	const source = value as Partial<AuthUserInfo>;
	if (
		typeof source.id !== "number" ||
		typeof source.username !== "string" ||
		typeof source.role !== "string" ||
		typeof source.status !== "string"
	) {
		return null;
	}
	return {
		email: typeof source.email === "string" ? source.email : "",
		email_change_pending: source.email_change_pending === true,
		// A user cached before the standing existed reads as unchecked until `/auth/me` answers.
		email_standing: EMAIL_STANDINGS.includes(
			source.email_standing as UserEmailStanding,
		)
			? (source.email_standing as UserEmailStanding)
			: "unchecked",
		id: source.id,
		must_change_password:
			typeof source.must_change_password === "boolean"
				? source.must_change_password
				: false,
		// A user cached before the field existed has a password: accounts created by an
		// external provider read it from `/auth/me` (the cache is replaced on the next answer).
		has_password:
			typeof source.has_password === "boolean" ? source.has_password : true,
		operator_scopes: Array.isArray(source.operator_scopes)
			? (source.operator_scopes
					.map((value) =>
						typeof value === "string"
							? (LEGACY_OPERATOR_SCOPE_IDS[value] ?? value)
							: value,
					)
					.filter(
						(value): value is PermissionId =>
							typeof value === "string" &&
							OPERATOR_SCOPES.includes(
								value as (typeof OPERATOR_SCOPES)[number],
							),
					) as PermissionId[])
			: [],
		profile: source.profile ?? defaultUserProfile(),
		username: source.username,
		role: source.role,
		status: source.status,
	} as CachedAuthUser;
}

function cachedUserToAuthUser(user: CachedAuthUser): AuthUserInfo {
	return {
		...user,
		profile: user.profile ?? defaultUserProfile(),
	};
}

function readStoredUser(): AuthUserInfo | null {
	try {
		const raw =
			readStorageItem("local", STORAGE_KEYS.cachedUser) ??
			readStorageItem("local", STORAGE_KEYS.legacyUser);
		if (!raw) return null;

		const cached = sanitizeCachedUser(JSON.parse(raw));
		if (!cached) {
			removeStorageItem("local", STORAGE_KEYS.cachedUser);
			removeStorageItem("local", STORAGE_KEYS.legacyUser);
			return null;
		}

		writeJsonStorageItem("local", STORAGE_KEYS.cachedUser, cached);
		removeStorageItem("local", STORAGE_KEYS.legacyUser);
		return cachedUserToAuthUser(cached);
	} catch {
		return null;
	}
}

function persistUser(user: AuthUserInfo | null) {
	try {
		const cached = sanitizeCachedUser(user);
		if (cached) {
			writeJsonStorageItem("local", STORAGE_KEYS.cachedUser, cached);
			removeStorageItem("local", STORAGE_KEYS.legacyUser);
			return;
		}
		removeStorageItem("local", STORAGE_KEYS.cachedUser);
		removeStorageItem("local", STORAGE_KEYS.legacyUser);
	} catch {
		// Storage can be unavailable in private contexts; auth still relies on cookies.
	}
}

function readStoredExpiresAt(): number | null {
	try {
		const raw = readStorageItem("session", STORAGE_KEYS.authExpiresAt);
		if (!raw) return null;
		const expiresAt = Number(raw);
		if (!Number.isFinite(expiresAt) || expiresAt <= Date.now()) {
			removeStorageItem("session", STORAGE_KEYS.authExpiresAt);
			return null;
		}
		return expiresAt;
	} catch {
		return null;
	}
}

function persistExpiresAt(expiresAt: number | null) {
	try {
		if (expiresAt === null) {
			removeStorageItem("session", STORAGE_KEYS.authExpiresAt);
			return;
		}
		writeStorageItem("session", STORAGE_KEYS.authExpiresAt, String(expiresAt));
	} catch {
		// Storage failures should not break cookie-backed auth.
	}
}

function readStoredAccessReview(): boolean {
	try {
		return readStorageItem("session", STORAGE_KEYS.authAccessReview) === "1";
	} catch {
		return false;
	}
}

function persistAccessReview(required: boolean) {
	try {
		if (required) {
			writeStorageItem("session", STORAGE_KEYS.authAccessReview, "1");
		} else {
			removeStorageItem("session", STORAGE_KEYS.authAccessReview);
		}
	} catch {
		// Storage failures should not break cookie-backed auth; the server still refuses
		// every other route with `auth.access_review_required`.
	}
}

function expiresAtFromToken(
	response: Pick<AuthTokenResponse, "expires_in">,
): number | null {
	const expiresIn = Number(response.expires_in);
	if (!Number.isFinite(expiresIn) || expiresIn <= 0) {
		return null;
	}
	return Date.now() + expiresIn * 1000;
}

/**
 * A token response: the access lifetime and, where the route answers one, the
 * session's restriction (a registration's response has none: its session is full).
 */
type TokenResponse = Pick<AuthTokenResponse, "expires_in"> &
	Partial<Pick<AuthTokenResponse, "status">>;

function persistSession(response: TokenResponse): number | null {
	const expiresAt = expiresAtFromToken(response);
	persistExpiresAt(expiresAt);
	persistAccessReview(response.status === "access_review_required");
	return expiresAt;
}

/**
 * Applies a winning tab's session facts to this tab's persisted session state
 * (the adopt path of `refresh`), with the same persistence rules as
 * `persistSession`. Only facts the success event actually carries are
 * written: an event from a tab predating a member must not clear this tab's
 * own stored value. Returns the adopted expiry, or `undefined` when the event
 * carried none (the caller keeps its own stored expiry). The expiry is the
 * winner's absolute moment, applied as broadcast — not re-derived here, so
 * the handover delay cannot extend it.
 */
function persistPeerSessionFacts(
	facts: CrossTabSessionFacts,
): number | undefined {
	let expiresAt: number | undefined;
	if (facts.expiresAt !== undefined) {
		expiresAt = facts.expiresAt;
		persistExpiresAt(expiresAt);
	}
	if (facts.accessReviewRequired !== undefined) {
		persistAccessReview(facts.accessReviewRequired);
	}
	return expiresAt;
}

function clearPersistedAuth() {
	clearLegacyTokenStorage();
	persistUser(null);
	persistExpiresAt(null);
	persistAccessReview(false);
}

function authStateFromUser(user: AuthUserInfo | null) {
	return {
		user,
		...deriveAuthFlags(user),
		accessReviewRequired: user !== null && readStoredAccessReview(),
	};
}

function setAuthenticatedState(
	set: (state: Partial<AuthState>) => void,
	user: AuthUserInfo,
	expiresAt: number | null,
) {
	sessionGeneration += 1;
	persistUser(user);
	if (expiresAt !== null) {
		persistExpiresAt(expiresAt);
	}
	set({
		...authStateFromUser(user),
		checking: false,
		error: null,
		errorCode: null,
		expiresAt,
		isAuthStale: false,
		bootOffline: false,
	});
}

async function syncUserAfterTokenResponse(
	set: (state: Partial<AuthState>) => void,
	response: TokenResponse,
) {
	const expiresAt = persistSession(response);
	const user = await authService.me();
	setAuthenticatedState(set, user, expiresAt);
}

function syncProfile(
	set: (state: Partial<AuthState>) => void,
	get: () => AuthState,
	profile: UserProfileInfo,
) {
	const currentUser = get().user;
	if (!currentUser) return;
	setAuthenticatedState(
		set,
		{ ...currentUser, profile },
		get().expiresAt ?? readStoredExpiresAt(),
	);
}

function syncAdminUser(
	set: (state: Partial<AuthState>) => void,
	get: () => AuthState,
	adminUser: AdminUserInfo,
) {
	const currentUser = get().user;
	if (!currentUser || currentUser.id !== adminUser.id) return;
	setAuthenticatedState(
		set,
		{
			...currentUser,
			email: adminUser.email,
			email_standing: adminUser.email_standing,
			profile: adminUser.profile,
			must_change_password: adminUser.must_change_password,
			operator_scopes: adminUser.operator_scopes,
			role: adminUser.role,
			status: adminUser.status,
			username: adminUser.username,
		},
		get().expiresAt ?? readStoredExpiresAt(),
	);
}

function clearLegacyTokenStorage() {
	try {
		removeStorageItem("local", STORAGE_KEYS.legacyAccessToken);
		removeStorageItem("local", STORAGE_KEYS.legacyRefreshToken);
	} catch {
		// ignore storage failures
	}
}

function deriveAuthFlags(user: AuthUserInfo | null) {
	const operatorScopes = user?.operator_scopes ?? [];
	const isAdmin = user?.role === "admin";
	const isOperator = user?.role === "operator";
	return {
		isAuthenticated: Boolean(user),
		isAdmin,
		isOperator,
		operatorScopes,
		canAccessAdminShell:
			isAdmin ||
			(isOperator && firstAdminPathForScopes(operatorScopes) != null),
	};
}

function apiErrorCode(error: unknown): ApiClientErrorCode | null {
	return error instanceof ApiError ? error.code : null;
}

/** Back-off between `/auth/me` re-checks after a refresh; the last repeats. */
const IDENTITY_RECHECK_DELAYS_MS = [1000, 2000, 5000, 10000, 30000] as const;

/**
 * Bumped by every session change (sign-in, refresh, clear), so a background
 * identity re-check that outlived its session can never write over a newer
 * one.
 */
let sessionGeneration = 0;

function delay(ms: number) {
	return new Promise<void>((resolve) => setTimeout(resolve, ms));
}

/**
 * Re-reads `/auth/me` after a refresh (local or an adopted peer's) and
 * commits the identity the rotated cookie belongs to. This is the one
 * post-rotation identity sync; it runs OUTSIDE the cross-tab refresh lock,
 * because a 401 token error on this read re-enters the refresh chain through
 * the http interceptor, and reading under the origin-wide lock would let the
 * tab deadlock itself. A transient failure re-checks in the background; a
 * definitive one ends the session through the caller.
 */
async function syncIdentityAfterRefresh(
	set: (state: Partial<AuthState>) => void,
	get: () => AuthState,
	expiresAt: number | null,
): Promise<void> {
	let user: AuthUserInfo;
	try {
		user = await authService.me();
	} catch (error) {
		// The session may be valid but its owner is unknown: drop the old
		// identity and hold the guards in the checking state instead of
		// showing it.
		persistUser(null);
		set({
			...authStateFromUser(null),
			checking: true,
			error: getApiErrorMessage(error),
			errorCode: apiErrorCode(error),
			expiresAt,
			isAuthStale: true,
			bootOffline: false,
		});
		if (isTransientApiFailure(error)) {
			void recheckIdentityAfterRefresh(set, get, expiresAt, sessionGeneration);
		}
		throw error;
	}
	setAuthenticatedState(set, user, expiresAt);
}

/**
 * Re-reads `/auth/me` until it answers after a refresh whose identity read
 * failed transiently. Until then the store holds no user (`checking`), so no
 * screen can show the previous account's data under the new cookie.
 */
async function recheckIdentityAfterRefresh(
	set: (state: Partial<AuthState>) => void,
	get: () => AuthState,
	expiresAt: number | null,
	generation: number,
): Promise<void> {
	for (let attempt = 0; ; attempt += 1) {
		await delay(
			IDENTITY_RECHECK_DELAYS_MS[
				Math.min(attempt, IDENTITY_RECHECK_DELAYS_MS.length - 1)
			],
		);
		if (generation !== sessionGeneration) return;
		try {
			const user = await authService.me();
			if (generation !== sessionGeneration) return;
			setAuthenticatedState(set, user, expiresAt);
			return;
		} catch (error) {
			if (generation !== sessionGeneration) return;
			if (!isTransientApiFailure(error)) {
				get().clear();
				return;
			}
		}
	}
}

const initialUser = readStoredUser();
const initialFlags = deriveAuthFlags(initialUser);
const initialExpiresAt = readStoredExpiresAt();
clearLegacyTokenStorage();

export const useAuthStore = create<AuthState>((set, get) => ({
	user: initialUser,
	checking: true,
	error: null,
	errorCode: null,
	expiresAt: initialExpiresAt,
	isAuthStale: Boolean(initialUser),
	bootOffline: false,
	isAuthenticated: initialFlags.isAuthenticated,
	accessReviewRequired: initialUser !== null && readStoredAccessReview(),
	isAdmin: initialFlags.isAdmin,
	isOperator: initialFlags.isOperator,
	operatorScopes: initialFlags.operatorScopes,
	canAccessAdminShell: initialFlags.canAccessAdminShell,
	hasPermissionId(scope) {
		const state = get();
		return state.isAdmin || state.operatorScopes.includes(scope);
	},
	async bootstrap() {
		if (inFlightBootstrap) return inFlightBootstrap;

		inFlightBootstrap = (async () => {
			set({ checking: true, error: null, errorCode: null, bootOffline: false });
			try {
				const user = await authService.me();
				setAuthenticatedState(
					set,
					user,
					get().expiresAt ?? readStoredExpiresAt(),
				);
			} catch (error) {
				const errorCode = apiErrorCode(error);
				if (isApiConnectionError(error)) {
					const currentUser = get().user;
					if (currentUser) {
						set({
							...authStateFromUser(currentUser),
							checking: false,
							error: getApiErrorMessage(error),
							errorCode,
							expiresAt: get().expiresAt ?? readStoredExpiresAt(),
							isAuthStale: true,
						});
						return;
					}
					set({
						...authStateFromUser(null),
						checking: false,
						error: getApiErrorMessage(error),
						errorCode,
						expiresAt: null,
						isAuthStale: false,
						bootOffline: true,
					});
					return;
				}

				clearPersistedAuth();
				set({
					...authStateFromUser(null),
					checking: false,
					error: getApiErrorMessage(error),
					errorCode,
					expiresAt: null,
					isAuthStale: false,
					bootOffline: false,
				});
			} finally {
				inFlightBootstrap = null;
			}
		})();

		return inFlightBootstrap;
	},
	async setup(username, email, password, publicSiteUrl) {
		const response = await authService.setup({
			username,
			email,
			password,
			public_site_url: publicSiteUrl,
		});
		await syncUserAfterTokenResponse(set, response);
	},
	async register(username, email, password, captcha) {
		const response = await authService.register({
			username,
			email,
			password,
			captcha_challenge_id: captcha?.challengeId,
			captcha_answer: captcha?.answer,
		});
		if (response.requires_activation) {
			clearPersistedAuth();
			set({
				...authStateFromUser(null),
				checking: false,
				error: null,
				errorCode: null,
				expiresAt: null,
				isAuthStale: false,
			});
			return response;
		}
		await syncUserAfterTokenResponse(set, response);
		return response;
	},
	async activateAccount(token, password) {
		const response = await authService.activateAccount({ token, password });
		await syncUserAfterTokenResponse(set, response);
	},
	async login(identifier, password, captcha) {
		const response = await authService.login({
			identifier,
			password,
			captcha_challenge_id: captcha?.challengeId,
			captcha_answer: captcha?.answer,
		});
		await syncUserAfterTokenResponse(set, response);
	},
	async changePassword(currentPassword, newPassword) {
		const response = await authService.changePassword({
			current_password: currentPassword ?? null,
			new_password: newPassword,
		});
		await syncUserAfterTokenResponse(set, response);
	},
	async confirmPasswordReset(token, newPassword) {
		const response = await authService.confirmPasswordReset({
			token,
			new_password: newPassword,
		});
		if (!response.session) return false;
		await syncUserAfterTokenResponse(set, response.session);
		return true;
	},
	async finishAccessReview() {
		let response: AuthTokenResponse;
		try {
			response = await authService.finishAccessReview();
		} catch (error) {
			// No review is due (finished in another tab, say): the session goes on as it is.
			if (
				error instanceof ApiError &&
				error.code === "auth.access_review_not_due"
			) {
				persistAccessReview(false);
				set({ accessReviewRequired: false });
				return;
			}
			throw error;
		}
		await syncUserAfterTokenResponse(set, response);
	},
	async acceptInvitation(token, username, password, captcha) {
		return await authService.acceptInvitation(token, {
			username,
			password,
			captcha_challenge_id: captcha?.challengeId,
			captcha_answer: captcha?.answer,
		});
	},
	async loginWithPasskey(flowId, credential) {
		const response = await authService.finishPasskeyLogin(flowId, credential);
		await syncUserAfterTokenResponse(set, response);
	},
	async confirmExternalMailStep(pending, token) {
		const answer = await externalAuthService.confirmMailStep({
			pending,
			token,
		});
		if (
			answer.status === "authenticated" ||
			answer.status === "password_change_required" ||
			answer.status === "access_review_required"
		) {
			await syncUserAfterTokenResponse(set, {
				expires_in: answer.expires_in ?? 0,
				status: answer.status,
			});
		}
		return answer;
	},
	async refreshUser() {
		// A sign-in or refresh can switch the session while this read is in
		// flight; a late answer belongs to the old session and must not
		// overwrite the newer one (same generation guard as the re-check
		// after a refresh).
		const generation = sessionGeneration;
		const user = await authService.me();
		if (generation !== sessionGeneration) return;
		setAuthenticatedState(set, user, get().expiresAt ?? readStoredExpiresAt());
	},
	async refreshQuotas() {
		if (!get().user) return;
		const generation = sessionGeneration;
		const user = await authService.me({ force: true });
		if (generation !== sessionGeneration) return;
		setAuthenticatedState(set, user, get().expiresAt ?? readStoredExpiresAt());
	},
	async updateProfile(data) {
		const profile = await authService.updateProfile(data);
		syncProfile(set, get, profile);
		return profile;
	},
	async setAvatarSource(data) {
		const profile = await authService.setAvatarSource(data);
		syncProfile(set, get, profile);
		return profile;
	},
	async uploadAvatar(file) {
		const profile = await authService.uploadAvatar(file);
		syncProfile(set, get, profile);
		return profile;
	},
	syncCurrentUserFromAdminUser(user) {
		syncAdminUser(set, get, user);
	},
	async refresh() {
		// Front-end first line: at most one tab refreshes the shared cookie at a
		// time, and a losing tab adopts the winner's result instead of issuing a
		// second refresh. The backend same-client stale-refresh grace window
		// (Forge REFRESH_REUSE_GRACE, 10s) stays the backstop for the races a
		// best-effort browser lock cannot rule out (a tab suspended past its
		// lease, a crashed waiter taking over an expired one).
		//
		// The lock covers only the token rotation: `/auth/refresh` never re-enters
		// the interceptor's refresh retry (it is in the skip list), while the
		// identity read below can, so it must run outside the lock.
		let expiresAt: number | null = null;
		const outcome = await runWithCrossTabRefreshLock(
			async () => {
				sessionGeneration += 1;
				const response = await authService.refresh();
				expiresAt = persistSession(response);
				// The winner's session facts ride with its success event, so the
				// tabs adopting its result do not keep their own pre-rotation
				// expiry and access-review state. The expiry goes out as the
				// absolute moment persistSession computed, so an adopting tab
				// does not re-derive it from its own (later) now.
				return {
					expiresAt: expiresAt ?? undefined,
					accessReviewRequired: response.status === "access_review_required",
				};
			},
			{
				// A refresh the server definitively rejected ends the shared session
				// in every waiting tab; a transient failure (offline, rate limited)
				// must not.
				classifyError: (error) =>
					isTokenAuthError(error) ? "auth" : "transient",
			},
		);
		if (outcome.refreshedLocally) {
			await syncIdentityAfterRefresh(set, get, expiresAt);
			return;
		}
		// Another tab refreshed the shared cookie: adopt its result by re-reading
		// the identity the rotated cookie belongs to instead of refreshing again.
		// The cached profile and its in-flight read belong to the pre-rotation
		// cookie, so the adopt read must go to the server.
		sessionGeneration += 1;
		invalidateMeCache();
		// The winner's facts carry the rotated expiry and access-review state;
		// an older tab's event without them leaves this tab's stored values.
		const adoptedExpiresAt = outcome.peerSession
			? persistPeerSessionFacts(outcome.peerSession)
			: undefined;
		await syncIdentityAfterRefresh(
			set,
			get,
			adoptedExpiresAt ?? get().expiresAt ?? readStoredExpiresAt(),
		);
	},
	async logout() {
		try {
			await authService.logout();
		} finally {
			get().clear();
		}
	},
	clear() {
		sessionGeneration += 1;
		clearPersistedAuth();
		set({
			...authStateFromUser(null),
			error: null,
			errorCode: null,
			checking: false,
			expiresAt: null,
			isAuthStale: false,
		});
	},
}));
