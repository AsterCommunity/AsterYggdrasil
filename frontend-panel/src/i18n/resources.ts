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
 * chunk, so only the requested files are ever fetched. Domains that outgrow a
 * single file split into `locales/<lang>/<file>/<part>.json` and are merged
 * under the original top-level key (see `SPLIT_LOCALE_FILES`).
 */
export const LOCALE_FILE_MODULES = import.meta.glob(
	"./locales/*/*.json",
) as Record<string, LocaleFileLoader>;

const SPLIT_LOCALE_MODULES = import.meta.glob(
	"./locales/*/errors/*.json",
) as Record<string, LocaleFileLoader>;

const SPLIT_LOCALE_FILES = {
	errors: [
		"avatar",
		"auth",
		"external-auth",
		"generic",
		"operations",
		"passkey",
		"profile",
		"texture",
		"user",
	],
} as const satisfies Record<string, readonly string[]>;

type SplitLocaleFile = keyof typeof SPLIT_LOCALE_FILES;

function localeModulePath(lang: BundledLocale, file: string) {
	return `./locales/${lang}/${file}.json`;
}

function splitLocaleModulePath(
	lang: BundledLocale,
	file: SplitLocaleFile,
	part: string,
) {
	return `./locales/${lang}/${file}/${part}.json`;
}

async function loadSplitLocaleFile(
	lang: BundledLocale,
	file: SplitLocaleFile,
): Promise<LocaleFilePart> {
	const contents = await Promise.all(
		SPLIT_LOCALE_FILES[file].map(async (part) => {
			const path = splitLocaleModulePath(lang, file, part);
			const loader = SPLIT_LOCALE_MODULES[path];
			if (!loader) {
				throw new Error(`Missing i18n locale module: ${path}`);
			}
			return [part, (await loader()).default] as const;
		}),
	);
	const merged: Record<string, unknown> = {};
	const owners = new Map<string, string>();
	for (const [part, content] of contents) {
		for (const [key, value] of Object.entries(content)) {
			const owner = owners.get(key);
			if (owner !== undefined) {
				throw new Error(
					`Duplicate i18n key "${file}.${key}" defined in both "${owner}" and "${part}" split locale files`,
				);
			}
			owners.set(key, part);
			merged[key] = value;
		}
	}
	return { file: `${lang}/${file}.json`, content: { [file]: merged } };
}

export async function loadLocaleFile(
	lang: BundledLocale,
	file: string,
): Promise<LocaleFilePart> {
	if (Object.hasOwn(SPLIT_LOCALE_FILES, file)) {
		return loadSplitLocaleFile(lang, file as SplitLocaleFile);
	}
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
