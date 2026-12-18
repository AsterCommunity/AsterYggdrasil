export const CSRF_HEADER_NAME = "X-CSRF-Token";

/**
 * The CSRF cookie's name as the server names it for this origin (the public
 * frontend config's `csrf_cookie_name`: `__Host-` over HTTPS). Until the config
 * is known no header is sent, and the server refuses cookie-authenticated
 * unsafe requests.
 */
let csrfCookieName: string | null = null;

export function setCsrfCookieName(name: string | null) {
	csrfCookieName = name;
}

/** Whether the server has named the CSRF cookie yet (the frontend config is known). */
export function hasCsrfCookieName(): boolean {
	return csrfCookieName !== null;
}

export function readCookie(name: string): string | null {
	if (typeof document === "undefined") {
		return null;
	}

	const encodedName = `${encodeURIComponent(name)}=`;
	for (const part of document.cookie.split(";")) {
		const trimmed = part.trim();
		if (!trimmed.startsWith(encodedName)) {
			continue;
		}

		const value = trimmed.slice(encodedName.length);
		return decodeURIComponent(value);
	}

	return null;
}

export function getCsrfToken(): string | null {
	return csrfCookieName === null ? null : readCookie(csrfCookieName);
}
