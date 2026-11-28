import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import {
	ALL_LOCALE_FILES,
	type BundledLocale,
	INITIAL_LOCALE_FILES,
	loadLocaleParts,
	mergeLocaleFiles,
	SUPPORTED_LANGUAGES,
} from "@/i18n/resources";
import { readStorageItem, STORAGE_KEYS, writeStorageItem } from "@/lib/storage";

/**
 * BCP 47 document tag for each supported UI language; index.html hardcodes
 * `lang="en"`, so the active locale has to be mirrored onto <html lang> here.
 */
const DOCUMENT_LANGUAGE_TAGS = {
	"en-US": "en-US",
	"zh-CN": "zh-CN",
} as const satisfies Record<string, string>;

const FALLBACK_LANGUAGE: BundledLocale = "en-US";

export function documentLanguageTag(language: string) {
	const tag =
		DOCUMENT_LANGUAGE_TAGS[language as keyof typeof DOCUMENT_LANGUAGE_TAGS];
	if (tag) {
		return tag;
	}
	return language.split("-")[0] || language;
}

function syncDocumentLanguage(language: string) {
	if (typeof document === "undefined") {
		return;
	}
	document.documentElement.lang = documentLanguageTag(language);
}

function normalizeLanguage(language?: string | null): BundledLocale {
	if (SUPPORTED_LANGUAGES.includes(language as BundledLocale)) {
		return language as BundledLocale;
	}
	if (language?.toLowerCase().startsWith("zh")) {
		return "zh-CN";
	}
	return FALLBACK_LANGUAGE;
}

export function detectLanguage() {
	const stored = readStorageItem("local", STORAGE_KEYS.languagePreference);
	if (SUPPORTED_LANGUAGES.includes(stored as BundledLocale)) {
		return stored as BundledLocale;
	}

	if (typeof navigator === "undefined") {
		return FALLBACK_LANGUAGE;
	}
	const preferred = navigator.languages?.[0] ?? navigator.language;
	return normalizeLanguage(preferred);
}

export function persistLanguagePreference(language: string) {
	if (!SUPPORTED_LANGUAGES.includes(language as BundledLocale)) {
		return false;
	}
	return writeStorageItem("local", STORAGE_KEYS.languagePreference, language);
}

const loadedLocaleFiles = new Map<BundledLocale, Set<string>>();
const inFlightFileLoads = new Map<string, Promise<void>>();

function loadedFilesFor(lang: BundledLocale) {
	let loaded = loadedLocaleFiles.get(lang);
	if (!loaded) {
		loaded = new Set();
		loadedLocaleFiles.set(lang, loaded);
	}
	return loaded;
}

function missingFiles(lang: BundledLocale, files: readonly string[]) {
	const loaded = loadedFilesFor(lang);
	return files.filter((file) => !loaded.has(file));
}

function loadFileIntoBundle(lang: BundledLocale, file: string): Promise<void> {
	const loadPromise = loadLocaleParts(lang, [file])
		.then((parts) => {
			i18next.addResourceBundle(
				lang,
				"frontend",
				mergeLocaleFiles(parts),
				true,
				true,
			);
			loadedFilesFor(lang).add(file);
		})
		.finally(() => {
			inFlightFileLoads.delete(`${lang}:${file}`);
		});

	inFlightFileLoads.set(`${lang}:${file}`, loadPromise);
	return loadPromise;
}

/**
 * Loads the given locale files for a language and merges them into the single
 * `frontend` namespace. Files already merged (or currently in flight) are
 * skipped, so calls are idempotent and safe to race.
 */
export async function ensureLocaleFiles(
	language: string,
	files: readonly string[],
): Promise<void> {
	const lang = normalizeLanguage(language);
	const missing = missingFiles(lang, files);
	if (missing.length === 0) {
		return;
	}

	await Promise.all(
		missing.map((file) => {
			const key = `${lang}:${file}`;
			return inFlightFileLoads.get(key) ?? loadFileIntoBundle(lang, file);
		}),
	);
}

/**
 * Loads every locale file for a language. Used by the idle startup warmup and
 * before language switches so no `t()` call can ever hit a missing key. The
 * fallback language is loaded alongside non-English languages to keep
 * `fallbackLng` meaningful even before a full warmup completes.
 */
export function ensureAllLocaleFiles(
	language: string = i18next.language,
): Promise<void> {
	const lang = normalizeLanguage(language);
	const languages =
		lang === FALLBACK_LANGUAGE
			? ([lang] as const)
			: ([lang, FALLBACK_LANGUAGE] as const);
	return Promise.all(
		languages.map((target) => ensureLocaleFiles(target, ALL_LOCALE_FILES)),
	).then(() => undefined);
}

const IDLE_WARMUP_TIMEOUT_MS = 3000;
const IDLE_WARMUP_FALLBACK_DELAY_MS = 1200;

/**
 * Locale file groups per route area. Deep links into these areas must not
 * render raw keys before the idle warmup gets there, so the area gates
 * await these before mounting their children.
 */
export const ACCOUNT_LOCALE_FILES = ["account", "settings"] as const;
export const ADMIN_LOCALE_FILES = [
	"admin",
	"admin-audit",
	"admin-external-auth",
	"admin-tasks",
	"admin-users",
] as const;

export async function ensureLocaleFilesForArea(
	area: "account" | "admin",
	language: string = i18next.language,
): Promise<void> {
	const files =
		area === "account"
			? ACCOUNT_LOCALE_FILES
			: (ADMIN_LOCALE_FILES as readonly string[]);
	await ensureLocaleFiles(language, files);
}

/**
 * Schedules the deferred locale files (account, settings, admin) to load once
 * the browser is idle, so the first paint only pays for the initial file set
 * while later navigation never sees missing keys.
 */
export function scheduleLocaleWarmup() {
	if (typeof window === "undefined") {
		return;
	}

	const warm = () => {
		void ensureAllLocaleFiles().catch((error: unknown) => {
			console.warn("[i18n] locale warmup failed", error);
		});
	};

	if ("requestIdleCallback" in window) {
		window.requestIdleCallback(warm, { timeout: IDLE_WARMUP_TIMEOUT_MS });
		return;
	}

	globalThis.setTimeout(warm, IDLE_WARMUP_FALLBACK_DELAY_MS);
}

const lang = detectLanguage();
const initialParts = await loadLocaleParts(lang, INITIAL_LOCALE_FILES);

await i18next.use(initReactI18next).init({
	resources: { [lang]: { frontend: mergeLocaleFiles(initialParts) } },
	lng: lang,
	fallbackLng: FALLBACK_LANGUAGE,
	defaultNS: "frontend",
	interpolation: {
		escapeValue: false,
	},
	react: {
		bindI18nStore: "added",
	},
});
loadedFilesFor(lang);
for (const file of INITIAL_LOCALE_FILES) {
	loadedFilesFor(lang).add(file);
}

i18next.on("languageChanged", syncDocumentLanguage);
syncDocumentLanguage(i18next.language);

const _changeLanguage = i18next.changeLanguage.bind(i18next);
i18next.changeLanguage = async (newLanguage?: string, ...args) => {
	if (newLanguage) {
		const targetLanguage = normalizeLanguage(newLanguage);
		await ensureAllLocaleFiles(targetLanguage);
		return _changeLanguage(targetLanguage, ...args);
	}
	return _changeLanguage(newLanguage, ...args);
};

export { i18next };
