import { create } from "zustand";
import { readStorageItem, STORAGE_KEYS, writeStorageItem } from "@/lib/storage";

const FALLBACK_THEME_TRANSITION_CLASS = "theme-switching";
const FALLBACK_THEME_TRANSITION_DURATION_MS = 220;
const THEME_COLOR_LIGHT = "#f5f7fc";
const THEME_COLOR_DARK = "#111827";

const THEME_MODES = {
	light: "light",
	dark: "dark",
	system: "system",
} as const;

type ThemeMode = (typeof THEME_MODES)[keyof typeof THEME_MODES];
type ResolvedTheme = "light" | "dark";

const DEFAULT_THEME_MODE: ThemeMode = THEME_MODES.light;

type ThemeState = {
	mode: ThemeMode;
	resolvedTheme: ResolvedTheme;
	toggle: () => void;
	setMode: (mode: ThemeMode) => void;
};

let fallbackThemeTransitionTimer: ReturnType<typeof setTimeout> | null = null;
let systemThemeMediaQuery: MediaQueryList | null = null;

function isThemeMode(value: unknown): value is ThemeMode {
	return (
		value === THEME_MODES.light ||
		value === THEME_MODES.dark ||
		value === THEME_MODES.system
	);
}

function prefersDarkMode() {
	if (
		typeof window === "undefined" ||
		typeof window.matchMedia !== "function"
	) {
		return false;
	}
	return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

function resolveThemeMode(mode: ThemeMode): ResolvedTheme {
	if (mode === THEME_MODES.system) {
		return prefersDarkMode() ? THEME_MODES.dark : THEME_MODES.light;
	}
	return mode;
}

function readStoredThemeMode(): ThemeMode {
	const stored = readStorageItem("local", STORAGE_KEYS.themeMode);
	return isThemeMode(stored) ? stored : DEFAULT_THEME_MODE;
}

function persistThemeMode(mode: ThemeMode) {
	writeStorageItem("local", STORAGE_KEYS.themeMode, mode);
}

function updateThemeColor(resolved: ResolvedTheme) {
	const meta = document.querySelector('meta[name="theme-color"]');
	meta?.setAttribute(
		"content",
		resolved === THEME_MODES.dark ? THEME_COLOR_DARK : THEME_COLOR_LIGHT,
	);
}

function commitThemeMode(resolved: ResolvedTheme) {
	const html = document.documentElement;
	html.classList.toggle("dark", resolved === THEME_MODES.dark);
	updateThemeColor(resolved);
}

function prefersReducedMotion() {
	if (
		typeof window === "undefined" ||
		typeof window.matchMedia !== "function"
	) {
		return false;
	}
	return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function clearFallbackThemeTransition() {
	document.documentElement.classList.remove(FALLBACK_THEME_TRANSITION_CLASS);
	if (fallbackThemeTransitionTimer !== null) {
		clearTimeout(fallbackThemeTransitionTimer);
		fallbackThemeTransitionTimer = null;
	}
}

function runThemeTransition(
	updateCallback: () => void,
	options: { animate?: boolean } = {},
) {
	if (
		typeof document === "undefined" ||
		!options.animate ||
		prefersReducedMotion()
	) {
		updateCallback();
		return;
	}

	const html = document.documentElement;
	clearFallbackThemeTransition();
	html.classList.add(FALLBACK_THEME_TRANSITION_CLASS);
	updateCallback();
	fallbackThemeTransitionTimer = setTimeout(() => {
		clearFallbackThemeTransition();
	}, FALLBACK_THEME_TRANSITION_DURATION_MS);
}

function applyThemeMode(
	resolved: ResolvedTheme,
	options: { animate?: boolean } = {},
) {
	runThemeTransition(() => {
		commitThemeMode(resolved);
	}, options);
}

function handleSystemThemeChange() {
	const state = useThemeStore.getState();
	if (state.mode !== THEME_MODES.system) return;
	const resolved = resolveThemeMode(THEME_MODES.system);
	if (resolved === state.resolvedTheme) return;
	applyThemeMode(resolved, { animate: true });
	useThemeStore.setState({ resolvedTheme: resolved });
}

function ensureSystemThemeListener() {
	if (
		systemThemeMediaQuery ||
		typeof window === "undefined" ||
		typeof window.matchMedia !== "function"
	) {
		return;
	}
	systemThemeMediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
	if (typeof systemThemeMediaQuery.addEventListener === "function") {
		systemThemeMediaQuery.addEventListener("change", handleSystemThemeChange);
	} else if (typeof systemThemeMediaQuery.addListener === "function") {
		systemThemeMediaQuery.addListener(handleSystemThemeChange);
	}
}

/** Test-only seam: drop the cached media query between module resets. */
export function resetSystemThemeListenerForTests() {
	systemThemeMediaQuery = null;
}

const initialThemeMode = readStoredThemeMode();
const initialResolvedTheme = resolveThemeMode(initialThemeMode);

export function initThemeRuntime() {
	applyThemeMode(initialResolvedTheme);
	ensureSystemThemeListener();
}

export const useThemeStore = create<ThemeState>((set, get) => ({
	mode: initialThemeMode,
	resolvedTheme: initialResolvedTheme,
	toggle: () => {
		const nextMode =
			get().resolvedTheme === THEME_MODES.dark
				? THEME_MODES.light
				: THEME_MODES.dark;
		persistThemeMode(nextMode);
		applyThemeMode(nextMode, { animate: true });
		set({ mode: nextMode, resolvedTheme: nextMode });
	},
	setMode: (mode) => {
		if (!isThemeMode(mode)) return;
		const resolved = resolveThemeMode(mode);
		persistThemeMode(mode);
		if (mode === THEME_MODES.system) ensureSystemThemeListener();
		applyThemeMode(resolved, { animate: true });
		set({ mode, resolvedTheme: resolved });
	},
}));

export type { ResolvedTheme, ThemeMode };
export { THEME_MODES };
