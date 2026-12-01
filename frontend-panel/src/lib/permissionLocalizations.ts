import type { i18n as I18n } from "i18next";
import { logger } from "@/lib/logger";
import { permissionService } from "@/services/permissionService";
import type { PermissionLocalizationBundle } from "@/types/api";

/**
 * i18next namespace holding the backend-owned permission label translations.
 * Kept apart from the static `frontend` namespace so a server bundle can never
 * overwrite application copy; label lookups read it first and fall back to
 * the static keys.
 */
export const PERMISSION_LOCALIZATION_NAMESPACE = "aster_permissions";

/**
 * Upper bounds on one server bundle; larger payloads are rejected whole.
 * They mirror the backend's `MAX_MESSAGES` and `MAX_BUNDLE_UTF16_UNITS`
 * (keys plus texts, in UTF-16 code units, i.e. JavaScript string length),
 * so every bundle the server validates fits.
 */
export const MAX_PERMISSION_LOCALIZATION_MESSAGES = 512;
export const MAX_PERMISSION_LOCALIZATION_CHARACTERS = 256 * 1024;

/** Keys that could reach an object prototype or escape the namespace. */
function isUnsafeKey(key: string) {
	return (
		key === "__proto__" ||
		key === "constructor" ||
		key === "prototype" ||
		key.includes(":")
	);
}

type LocalizationRuntime = Pick<
	I18n,
	"addResourceBundle" | "language" | "removeResourceBundle"
>;

/**
 * Validates a server bundle and installs it as the complete permission
 * namespace of `language`. Throws when the payload is malformed or exceeds
 * the message/character budget; unsafe keys are dropped.
 */
export function installPermissionLocalizations(
	bundle: PermissionLocalizationBundle,
	language: string,
	i18n: Pick<I18n, "addResourceBundle" | "removeResourceBundle">,
) {
	const messages: unknown = bundle?.messages;
	if (!messages || typeof messages !== "object" || Array.isArray(messages)) {
		throw new Error("Invalid permission localization bundle");
	}
	const safeMessages: Record<string, string> = Object.create(null);
	let count = 0;
	let characters = 0;
	for (const [key, value] of Object.entries(messages)) {
		if (typeof value !== "string") {
			throw new Error("Invalid permission localization message");
		}
		count += 1;
		characters += key.length + value.length;
		if (
			count > MAX_PERMISSION_LOCALIZATION_MESSAGES ||
			characters > MAX_PERMISSION_LOCALIZATION_CHARACTERS
		) {
			throw new Error("Permission localization bundle exceeds budget");
		}
		if (isUnsafeKey(key)) continue;
		safeMessages[key] = value;
	}
	// Replace the whole namespace so keys removed server-side do not linger.
	i18n.removeResourceBundle(language, PERMISSION_LOCALIZATION_NAMESPACE);
	i18n.addResourceBundle(
		language,
		PERMISSION_LOCALIZATION_NAMESPACE,
		safeMessages,
		false,
		false,
	);
}

const loads = new Map<string, Promise<void>>();

/**
 * Fetches and installs the permission label bundle for the active language
 * once per language. Failures are display-only: they are logged, never
 * cached, and labels keep rendering from the static fallback keys.
 */
export function ensurePermissionLocalizations(
	i18n: LocalizationRuntime,
): Promise<void> {
	const language = i18n.language;
	if (!language) return Promise.resolve();
	const existing = loads.get(language);
	if (existing) return existing;
	const load = permissionService
		.localizations(language)
		.then((bundle) => installPermissionLocalizations(bundle, language, i18n))
		.catch((error: unknown) => {
			if (loads.get(language) === load) loads.delete(language);
			logger.warn(
				"permission label translations unavailable; using bundled fallbacks",
				error,
			);
		});
	loads.set(language, load);
	return load;
}
