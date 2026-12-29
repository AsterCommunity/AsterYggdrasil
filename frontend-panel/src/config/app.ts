export const DEFAULT_API_BASE_URL = "/api/v1";
export const DEFAULT_ROOT_BASE_URL = "";

const API_BASE_URL_META = "asteryggdrasil-api-base-url";
const ROOT_BASE_URL_META = "asteryggdrasil-root-base-url";
const PLACEHOLDER_MARKER = "%ASTERYGGDRASIL_";

function readMetaValue(name: string) {
	if (typeof document === "undefined") return undefined;
	const value = document
		.querySelector(`meta[name="${name}"]`)
		?.getAttribute("content")
		?.trim();
	if (!value || value.includes(PLACEHOLDER_MARKER)) return undefined;
	return value;
}

/**
 * Accepts an absolute http(s) URL or a root-relative path. Empty values,
 * unreplaced server placeholders, whitespace/control characters, protocol-
 * relative URLs, query/fragment suffixes, and credentials are rejected so a
 * bad meta entry falls back to the next source instead of producing broken
 * request or image URLs. Trailing slashes are removed so base + path joins
 * never double a slash.
 */
function hasDisallowedEndpointCharacters(value: string) {
	return [...value].some((char) => {
		const code = char.charCodeAt(0);
		return /\s/.test(char) || char === "\\" || code < 0x20 || code === 0x7f;
	});
}

function parseEndpointUrl(value: string | undefined): string | null {
	if (typeof value !== "string") return null;
	const trimmed = value.trim();
	if (
		!trimmed ||
		trimmed.includes(PLACEHOLDER_MARKER) ||
		hasDisallowedEndpointCharacters(trimmed)
	) {
		return null;
	}
	if (trimmed.startsWith("/")) {
		if (
			trimmed.startsWith("//") ||
			trimmed.includes("?") ||
			trimmed.includes("#") ||
			trimmed.split("/").some((segment) => segment === "." || segment === "..")
		) {
			return null;
		}
		return trimmed.replace(/\/+$/, "");
	}
	let parsed: URL;
	try {
		parsed = new URL(trimmed);
	} catch {
		return null;
	}
	if (
		(parsed.protocol !== "http:" && parsed.protocol !== "https:") ||
		!parsed.hostname ||
		parsed.username ||
		parsed.password ||
		parsed.search ||
		parsed.hash
	) {
		return null;
	}
	return `${parsed.origin}${parsed.pathname.replace(/\/+$/, "")}`;
}

function envString(value: unknown) {
	return typeof value === "string" ? value : undefined;
}

export function resolveApiBaseUrl(
	metaValue?: string,
	envValue?: string,
): string {
	return (
		parseEndpointUrl(metaValue) ??
		parseEndpointUrl(envValue) ??
		DEFAULT_API_BASE_URL
	);
}

export function resolveRootBaseUrl(
	metaValue?: string,
	envValue?: string,
): string {
	return (
		parseEndpointUrl(metaValue) ??
		parseEndpointUrl(envValue) ??
		DEFAULT_ROOT_BASE_URL
	);
}

export const config = {
	apiBaseUrl: resolveApiBaseUrl(
		readMetaValue(API_BASE_URL_META),
		envString(import.meta.env.VITE_API_BASE_URL),
	),
	rootBaseUrl: resolveRootBaseUrl(
		readMetaValue(ROOT_BASE_URL_META),
		envString(import.meta.env.VITE_ROOT_BASE_URL),
	),
	appName: "AsterYggdrasil",
} as const;

function isAbsoluteUrl(url: string) {
	return /^[a-z][a-z\d+.-]*:/i.test(url) || url.startsWith("//");
}

function joinBaseUrl(baseUrl: string, path: string) {
	return baseUrl ? `${baseUrl}${path}` : path;
}

/** Rebases a root-relative API path (for example an avatar URL) onto the API root. */
export function resolveApiUrl(url: string): string {
	if (!url || isAbsoluteUrl(url) || !url.startsWith("/")) return url;
	return joinBaseUrl(config.apiBaseUrl, url);
}

/** Rebases a root-relative backend resource path onto the configured site root. */
export function resolveRootUrl(url: string): string {
	if (!url || isAbsoluteUrl(url) || !url.startsWith("/")) return url;
	return config.rootBaseUrl ? joinBaseUrl(config.rootBaseUrl, url) : url;
}
