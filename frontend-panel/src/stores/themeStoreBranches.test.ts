import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { STORAGE_KEYS } from "@/lib/storage";

function mediaQueryList(options: {
	matches?: boolean;
	addEventListener?: (event: string, listener: EventListener) => void;
	removeEventListener?: (event: string, listener: EventListener) => void;
	addListener?: (listener: EventListener) => void;
}) {
	return {
		matches: options.matches ?? false,
		media: "",
		onchange: null,
		addEventListener: options.addEventListener,
		removeEventListener: options.removeEventListener,
		addListener: options.addListener,
		removeListener: vi.fn(),
		dispatchEvent: vi.fn(),
	} as unknown as MediaQueryList;
}

function mockMedia(options: {
	prefersDark?: boolean;
	reducedMotion?: boolean;
	addEventListener?: (event: string, listener: EventListener) => void;
	addListener?: (listener: EventListener) => void;
}) {
	vi.mocked(window.matchMedia).mockImplementation((query: string) => {
		const matches =
			query === "(prefers-color-scheme: dark)"
				? Boolean(options.prefersDark)
				: query === "(prefers-reduced-motion: reduce)"
					? Boolean(options.reducedMotion)
					: false;
		return mediaQueryList({
			matches,
			addEventListener: options.addEventListener,
			addListener: options.addListener,
		});
	});
}

async function loadStore() {
	vi.resetModules();
	return await import("@/stores/themeStore");
}

const originalMatchMedia = window.matchMedia;

beforeEach(() => {
	vi.useFakeTimers();
	localStorage.clear();
	document.documentElement.className = "";
	document.head.innerHTML = '<meta name="theme-color" content="#f5f7fc" />';
});

afterEach(() => {
	window.matchMedia = originalMatchMedia;
	vi.useRealTimers();
});

describe("themeStore toggle, persistence and fallbacks", () => {
	it("toggles between light and dark, persists the choice, and updates the meta color", async () => {
		mockMedia({ prefersDark: true });
		const { useThemeStore } = await loadStore();

		useThemeStore.getState().toggle();
		expect(useThemeStore.getState()).toMatchObject({
			mode: "dark",
			resolvedTheme: "dark",
		});
		expect(localStorage.getItem(STORAGE_KEYS.themeMode)).toBe("dark");
		expect(document.documentElement).toHaveClass("dark");
		expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute(
			"content",
			"#111827",
		);

		useThemeStore.getState().toggle();
		expect(useThemeStore.getState()).toMatchObject({
			mode: "light",
			resolvedTheme: "light",
		});
		expect(localStorage.getItem(STORAGE_KEYS.themeMode)).toBe("light");
		expect(document.documentElement).not.toHaveClass("dark");
		expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute(
			"content",
			"#f5f7fc",
		);
	});

	it("leaves system mode on the first toggle based on the resolved theme", async () => {
		localStorage.setItem(STORAGE_KEYS.themeMode, "system");
		mockMedia({ prefersDark: true });
		const { useThemeStore } = await loadStore();

		expect(useThemeStore.getState()).toMatchObject({
			mode: "system",
			resolvedTheme: "dark",
		});

		useThemeStore.getState().toggle();
		expect(useThemeStore.getState()).toMatchObject({
			mode: "light",
			resolvedTheme: "light",
		});
		expect(localStorage.getItem(STORAGE_KEYS.themeMode)).toBe("light");
	});

	it("ignores an unknown stored mode and an invalid setMode argument", async () => {
		localStorage.setItem(STORAGE_KEYS.themeMode, "sepia");
		mockMedia({});
		const { useThemeStore } = await loadStore();

		expect(useThemeStore.getState().mode).toBe("light");
		useThemeStore.getState().setMode("sepia" as never);
		expect(useThemeStore.getState()).toMatchObject({
			mode: "light",
			resolvedTheme: "light",
		});
		expect(localStorage.getItem(STORAGE_KEYS.themeMode)).toBe("sepia");
	});

	it("falls back to light and skips system listening when matchMedia is unavailable", async () => {
		localStorage.setItem(STORAGE_KEYS.themeMode, "system");
		window.matchMedia = undefined as unknown as typeof window.matchMedia;
		const { useThemeStore } = await loadStore();

		expect(useThemeStore.getState()).toMatchObject({
			mode: "system",
			resolvedTheme: "light",
		});

		expect(() => useThemeStore.getState().setMode("system")).not.toThrow();
		expect(useThemeStore.getState().resolvedTheme).toBe("light");

		useThemeStore.getState().setMode("dark");
		expect(useThemeStore.getState()).toMatchObject({
			mode: "dark",
			resolvedTheme: "dark",
		});
		expect(document.documentElement).toHaveClass("dark");
		expect(document.documentElement).toHaveClass("theme-switching");
	});

	it("supports the legacy addListener media query API and ignores stale changes", async () => {
		let prefersDark = false;
		const addListener = vi.fn();
		vi.mocked(window.matchMedia).mockImplementation((query: string) =>
			mediaQueryList({
				matches: query === "(prefers-color-scheme: dark)" ? prefersDark : false,
				addListener,
			}),
		);
		const { useThemeStore } = await loadStore();

		useThemeStore.getState().setMode("system");
		expect(addListener).toHaveBeenCalledTimes(1);
		const listener = addListener.mock.calls[0]?.[0] as (
			event: MediaQueryListEvent,
		) => void;

		prefersDark = true;
		listener({ matches: true } as MediaQueryListEvent);
		expect(useThemeStore.getState().resolvedTheme).toBe("dark");
		expect(document.documentElement).toHaveClass("dark");

		// Same resolved theme: no change.
		listener({ matches: true } as MediaQueryListEvent);

		// Not in system mode: OS changes are ignored.
		useThemeStore.getState().setMode("light");
		prefersDark = true;
		listener({ matches: true } as MediaQueryListEvent);
		expect(useThemeStore.getState().resolvedTheme).toBe("light");
	});

	it("registers the system listener once and re-registers after the test reset seam", async () => {
		const addEventListener = vi.fn();
		vi.mocked(window.matchMedia).mockImplementation((_query: string) =>
			mediaQueryList({
				matches: false,
				addEventListener,
			}),
		);
		const { useThemeStore, resetSystemThemeListenerForTests } =
			await loadStore();

		useThemeStore.getState().setMode("system");
		expect(addEventListener).toHaveBeenCalledTimes(1);
		expect(addEventListener).toHaveBeenCalledWith(
			"change",
			expect.any(Function),
		);

		useThemeStore.getState().setMode("system");
		expect(addEventListener).toHaveBeenCalledTimes(1);

		resetSystemThemeListenerForTests();
		useThemeStore.getState().setMode("system");
		expect(addEventListener).toHaveBeenCalledTimes(2);
	});

	it("initThemeRuntime applies the stored theme and installs the system listener", async () => {
		localStorage.setItem(STORAGE_KEYS.themeMode, "dark");
		const addEventListener = vi.fn();
		mockMedia({ addEventListener });
		const { initThemeRuntime } = await loadStore();

		initThemeRuntime();

		expect(document.documentElement).toHaveClass("dark");
		expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute(
			"content",
			"#111827",
		);
		expect(addEventListener).toHaveBeenCalledWith(
			"change",
			expect.any(Function),
		);
	});
});
