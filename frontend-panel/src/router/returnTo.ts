import { useLocation } from "react-router-dom";
import { adminPaths } from "@/router/routePaths";

const MINECRAFT_PROFILE_DETAIL_PATH =
	/^\/app\/admin\/minecraft-profiles\/[^/]+$/;
const USER_DETAIL_PATH = /^\/app\/admin\/users\/[^/]+$/;

const TEXTURE_DETAIL_ORIGINS = [
	adminPaths.textureLibrary,
	adminPaths.textureLibraryReviews,
	adminPaths.textureLibraryReports,
	adminPaths.textureLibraryTags,
] as const;

export const adminReturnPathGuards = {
	textureDetail: (pathname: string) =>
		(TEXTURE_DETAIL_ORIGINS as readonly string[]).includes(pathname) ||
		MINECRAFT_PROFILE_DETAIL_PATH.test(pathname),
	userDetail: (pathname: string) =>
		pathname === adminPaths.users ||
		pathname === adminPaths.minecraftProfiles ||
		MINECRAFT_PROFILE_DETAIL_PATH.test(pathname),
	minecraftProfileDetail: (pathname: string) =>
		pathname === adminPaths.minecraftProfiles ||
		USER_DETAIL_PATH.test(pathname),
	externalAuthEditor: (pathname: string) =>
		pathname === adminPaths.externalAuth,
	userInvitations: (pathname: string) => pathname === adminPaths.users,
} as const;

export type AdminReturnPathGuard =
	(typeof adminReturnPathGuards)[keyof typeof adminReturnPathGuards];

export function adminReturnToState(location: {
	pathname: string;
	search: string;
}) {
	return { returnTo: `${location.pathname}${location.search}` };
}

/**
 * Reads a same-admin return target from route state. Only admin paths are
 * accepted; query strings are preserved so filtered list pages come back
 * exactly as the user left them.
 */
export function readAdminReturnTo(
	state: unknown,
	allowPath: AdminReturnPathGuard,
): string | null {
	if (!state || typeof state !== "object" || !("returnTo" in state)) {
		return null;
	}
	const raw = (state as { returnTo?: unknown }).returnTo;
	if (typeof raw !== "string") return null;
	const value = raw.trim();
	if (
		!value.startsWith("/app/admin/") ||
		value.startsWith("//") ||
		/[\\\r\n]/.test(value)
	) {
		return null;
	}
	let url: URL;
	try {
		url = new URL(value, "http://admin.local");
	} catch {
		return null;
	}
	if (url.origin !== "http://admin.local" || !allowPath(url.pathname)) {
		return null;
	}
	return `${url.pathname}${url.search}`;
}

export function useAdminReturnTo({
	allowPath,
	fallback,
}: {
	allowPath: AdminReturnPathGuard;
	fallback: string;
}) {
	const location = useLocation();
	const returnTo = readAdminReturnTo(location.state, allowPath);
	return {
		returnTo,
		returnPathname: returnTo ? returnTo.split(/[?#]/, 1)[0] : null,
		backPath: returnTo ?? fallback,
	};
}
