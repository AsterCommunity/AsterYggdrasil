/**
 * The site is split by the first path segment: everything under `/app` is
 * this app, every other path belongs to the landing side. The built-in
 * landing is the app's own public pages: the home page at `/`
 * (`publicPaths.home`) and the texture library at `/textures`
 * (`TEXTURE_LIBRARY_BASE_PATH`). In the other landing modes those paths
 * belong to the deployment's own landing, so the app links to them with a
 * full document navigation.
 */
export const APP_BASE_PATH = "/app";

/** The public texture library, on the landing side. */
export const TEXTURE_LIBRARY_BASE_PATH = "/textures";

export const publicPaths = {
	home: "/",
	login: "/app/login",
	register: "/app/register",
	activate: "/app/activate",
	resetPassword: "/app/reset-password",
	textureLibrary: TEXTURE_LIBRARY_BASE_PATH,
	textureLibraryDetail: `${TEXTURE_LIBRARY_BASE_PATH}/:textureId`,
	invite: "/app/invite",
	init: "/app/init",
	tos: "/tos",
	privacy: "/privacy",
	externalAuthConfirmEmail: "/app/external-auth/confirm-email",
	externalAuthLink: "/app/external-auth/link",
} as const;

/** The query parameter naming an external sign-in's pending state. */
export const EXTERNAL_AUTH_PENDING_PARAM = "pending";

/** The link page of the pending external sign-in `pending`. */
export function externalAuthLinkPath(pending: string) {
	return `${publicPaths.externalAuthLink}?${EXTERNAL_AUTH_PENDING_PARAM}=${encodeURIComponent(pending)}`;
}

export function publicTexturePath(textureId: number | string) {
	return `${TEXTURE_LIBRARY_BASE_PATH}/${encodeURIComponent(String(textureId))}`;
}

export const accountPaths = {
	home: "/app/account",
	forcePasswordChange: "/app/force-password-change",
	accessReview: "/app/access-review",
	emailChangeConfirm: "/app/confirm-email",
	profiles: "/app/account/profiles",
	wardrobe: "/app/account/wardrobe",
	audit: "/app/account/audit",
	settings: "/app/account/settings",
	help: "/app/account/help",
	settingsSecurityCompat: "/app/settings/security",
} as const;

export const adminPaths = {
	home: "/app/admin",
	overview: "/app/admin",
	users: "/app/admin/users",
	userInvitations: "/app/admin/users/invitations",
	userGroups: "/app/admin/user-groups",
	externalAuth: "/app/admin/external-auth",
	externalAuthNew: "/app/admin/external-auth/new",
	externalAuthDetail: "/app/admin/external-auth/:providerId",
	yggdrasilForwarding: "/app/admin/yggdrasil-forwarding",
	textureLibrary: "/app/admin/texture-library",
	textureLibraryDetail: "/app/admin/texture-library/:textureId",
	textureLibraryReviews: "/app/admin/texture-library/reviews",
	textureLibraryReports: "/app/admin/texture-library/reports",
	textureLibraryTags: "/app/admin/texture-library/tags",
	audit: "/app/admin/audit",
	tasks: "/app/admin/tasks",
	settings: "/app/admin/settings",
	settingsCategory: "/app/admin/settings/:category",
	about: "/app/admin/about",
	minecraftProfiles: "/app/admin/minecraft-profiles",
	minecraftProfile: "/app/admin/minecraft-profiles/:uuid",
	userDetail: "/app/admin/users/:id",
} as const;

export function adminMinecraftProfilePath(uuid: string) {
	return `/app/admin/minecraft-profiles/${encodeURIComponent(uuid)}`;
}

export function adminExternalAuthProviderPath(id: number | string) {
	return `/app/admin/external-auth/${encodeURIComponent(String(id))}`;
}

export function adminTextureLibraryPath(textureId: number | string) {
	return `/app/admin/texture-library/${encodeURIComponent(String(textureId))}`;
}

export function adminUserPath(id: number | string) {
	return `/app/admin/users/${encodeURIComponent(String(id))}`;
}

export function adminSettingsCategoryPath(category: string) {
	return `/app/admin/settings/${encodeURIComponent(category)}`;
}

/**
 * Path part (before `?`/`#`) of `value` if it is already in the normal form
 * a browser would navigate to; `null` when normalization would change it
 * (literal or percent-encoded `.`/`..` segments, backslashes, ...), since
 * such a value could leave `/app` once the browser resolves it.
 */
function normalizedPathname(value: string) {
	const path = value.split(/[?#]/, 1)[0] ?? "";
	try {
		const parsed = new URL(path, "http://app.invalid");
		return parsed.pathname === path ? path : null;
	} catch {
		return null;
	}
}

/** Query parameter carrying the app route to return to after signing in. */
export const RETURN_TO_PARAM = "next";

/** Whether `pathname` is `base` itself or a path below it. */
function isWithin(pathname: string, base: string) {
	return pathname === base || pathname.startsWith(`${base}/`);
}

/**
 * Whether `pathname` belongs to the app routes under `/app`, which is also
 * the service worker's scope. The built-in landing pages (`/`, `/textures`)
 * render this bundle outside that scope.
 */
export function isAppPath(pathname: string) {
	return isWithin(pathname, APP_BASE_PATH);
}

/**
 * Accepts only paths inside the app (`/app` or `/app/...`) or the public
 * texture library (`/textures` or `/textures/...`) as post-login
 * destinations; anything else (other sites, protocol-relative URLs, dot
 * segments in any encoding, backslash tricks, the login page itself with or
 * without a query or fragment) falls back to the account home.
 */
export function safeReturnTo(value: string | null | undefined) {
	if (!value || [...value].some((char) => char.charCodeAt(0) < 0x20)) {
		return accountPaths.home;
	}
	const pathname = normalizedPathname(value);
	if (
		!pathname ||
		!(
			isWithin(pathname, APP_BASE_PATH) ||
			isWithin(pathname, TEXTURE_LIBRARY_BASE_PATH)
		) ||
		// Route matching is case-insensitive, so compare the same way.
		pathname.replace(/\/+$/, "").toLowerCase() === publicPaths.login
	) {
		return accountPaths.home;
	}
	return value;
}

/** Whether `path`, a checked return target, is a texture library page (landing side). */
export function isTextureLibraryPath(path: string) {
	return isWithin(normalizedPathname(path) ?? "", TEXTURE_LIBRARY_BASE_PATH);
}

/** Login route that returns to `target` (an app or library path) after signing in. */
export function loginPathWithReturn(target: string) {
	const returnTo = safeReturnTo(target);
	if (returnTo === accountPaths.home) return publicPaths.login;
	return `${publicPaths.login}?${RETURN_TO_PARAM}=${encodeURIComponent(returnTo)}`;
}

/**
 * Backend API endpoints under the auth plane. Shared by the HTTP transport
 * (refresh-skip matching) and the auth service so the path list has exactly
 * one owner.
 */
export const authApiPaths = {
	refresh: "/auth/refresh",
	login: "/auth/login",
	register: "/auth/register",
	logout: "/auth/logout",
	check: "/auth/check",
	setup: "/auth/setup",
	passkeyLoginStart: "/auth/passkeys/login/start",
	passkeyLoginFinish: "/auth/passkeys/login/finish",
	externalAuthProviders: "/auth/external-auth/providers",
} as const;

/** The anonymous frontend config: it names the CSRF cookie. */
export const frontendConfigApiPath = "/pub/frontend-config";

/**
 * API endpoints that must not trigger the token-refresh retry: the auth
 * endpoints, and the frontend config, which a refresh waits for (it names the
 * CSRF cookie the refresh sends).
 */
export const skipTokenRefreshApiPaths: readonly string[] = [
	...Object.values(authApiPaths),
	frontendConfigApiPath,
];
