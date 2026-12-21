type LocaleFileContent = Record<string, unknown>;

export interface LocaleFilePart {
	content: LocaleFileContent;
	file: string;
}

export type LocaleFileLoader = () => Promise<{ default: LocaleFileContent }>;

export const SUPPORTED_LANGUAGES = ["en-US", "zh-CN"] as const;
export type BundledLocale = (typeof SUPPORTED_LANGUAGES)[number];

/**
 * Locale files fetched before the first paint: everything the public entry,
 * login/register/init pages, the shell, error toasts, PWA prompts, and time
 * formatting need. Everything else (account area, settings, admin) is pulled
 * in later by the idle warmup so it never blocks startup.
 */
export const INITIAL_LOCALE_FILES = [
	"shell",
	"public",
	"errors",
	"pwa",
	"time",
] as const;

export const DEFERRED_LOCALE_FILES = [
	"account",
	"settings",
	"admin",
	"admin-audit",
	"admin-external-auth",
	"admin-tasks",
	"admin-users",
] as const;

export const ALL_LOCALE_FILES = [
	...INITIAL_LOCALE_FILES,
	...DEFERRED_LOCALE_FILES,
] as const;

/**
 * Lazy loaders for every locale JSON. Vite turns each entry into its own
 * chunk, so only the requested files are ever fetched.
 */
export const LOCALE_FILE_MODULES = import.meta.glob(
	"./locales/*/*.json",
) as Record<string, LocaleFileLoader>;

function localeModulePath(lang: BundledLocale, file: string) {
	return `./locales/${lang}/${file}.json`;
}

export async function loadLocaleFile(
	lang: BundledLocale,
	file: string,
): Promise<LocaleFilePart> {
	const loader = LOCALE_FILE_MODULES[localeModulePath(lang, file)];
	if (!loader) {
		throw new Error(
			`Missing i18n locale module: ${localeModulePath(lang, file)}`,
		);
	}
	return { file: `${lang}/${file}.json`, content: (await loader()).default };
}

export async function loadLocaleParts(
	lang: BundledLocale,
	files: readonly string[],
): Promise<LocaleFilePart[]> {
	return Promise.all(files.map((file) => loadLocaleFile(lang, file)));
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null && !Array.isArray(value);
}

function mergeFileInto(
	target: Record<string, unknown>,
	source: LocaleFileContent,
	part: LocaleFilePart,
	path: string[],
	leafOwners: Map<string, string>,
) {
	for (const [key, value] of Object.entries(source)) {
		const keyPath = [...path, key].join(".");
		// Prototype-pollution defense: locale keys come from trusted repo files
		// today, but the merge is generic — `__proto__`/`constructor` as data
		// keys would poison every object built here. Fail loudly instead.
		if (key === "__proto__" || key === "constructor" || key === "prototype") {
			throw new Error(`Invalid i18n key "${keyPath}"`);
		}
		const existing = target[key];
		if (existing === undefined) {
			if (isPlainObject(value)) {
				const child: Record<string, unknown> = {};
				target[key] = child;
				mergeFileInto(child, value, part, [...path, key], leafOwners);
			} else {
				target[key] = value;
				leafOwners.set(keyPath, part.file);
			}
			continue;
		}
		if (isPlainObject(existing) && isPlainObject(value)) {
			mergeFileInto(existing, value, part, [...path, key], leafOwners);
			continue;
		}
		if (existing === value) {
			continue;
		}
		throw new Error(
			`Duplicate i18n key "${keyPath}" defined in both "${leafOwners.get(keyPath) ?? "an earlier file"}" and "${part.file}" with different values`,
		);
	}
}

/**
 * Deep-merges locale files into the single `frontend` namespace and rejects
 * silent spread-order overrides: two files may share structural ancestors,
 * but a leaf key defined twice with different values throws at startup.
 */
export function mergeLocaleFiles(
	parts: LocaleFilePart[],
): Record<string, unknown> {
	const merged: Record<string, unknown> = {};
	const leafOwners = new Map<string, string>();
	for (const part of parts) {
		mergeFileInto(merged, part.content, part, [], leafOwners);
	}
	return merged;
}
