import { publicPaths } from "@/router/routePaths";

/**
 * Entry routes whose first screen never depends on the session: the public
 * landing pages and the guest-only auth flows. Keeping the initial auth
 * bootstrap off these paths lets them paint from cached state/config without
 * waiting for `/auth/me`; protected routes and the external-auth link page
 * still hydrate the session.
 */
const AUTH_ENTRY_PATHS = new Set<string>([
	publicPaths.login,
	publicPaths.register,
	publicPaths.activate,
	publicPaths.invite,
	publicPaths.resetPassword,
	publicPaths.externalAuthConfirmEmail,
	publicPaths.init,
]);

function normalizePathname(pathname: string) {
	const trimmed = pathname.replace(/\/+$/, "");
	return (trimmed || "/").toLowerCase();
}

export function isPublicLandingPath(pathname: string) {
	const normalized = normalizePathname(pathname);
	return (
		normalized === publicPaths.home ||
		normalized === publicPaths.textureLibrary ||
		normalized.startsWith(`${publicPaths.textureLibrary}/`) ||
		normalized === publicPaths.tos ||
		normalized === publicPaths.privacy
	);
}

export function shouldSkipInitialAuthCheck(pathname: string) {
	const normalized = normalizePathname(pathname);
	return isPublicLandingPath(normalized) || AUTH_ENTRY_PATHS.has(normalized);
}
