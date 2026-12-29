import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

function mockMotionPreference(reduced: boolean) {
	vi.mocked(window.matchMedia).mockImplementation((query: string) => ({
		matches: query === "(prefers-reduced-motion: reduce)" ? reduced : false,
		media: query,
		onchange: null,
		addEventListener: vi.fn(),
		removeEventListener: vi.fn(),
		addListener: vi.fn(),
		removeListener: vi.fn(),
		dispatchEvent: vi.fn(),
	}));
}

async function loadThemeStore() {
	vi.resetModules();
	return import("@/stores/themeStore");
}

describe("theme store transition", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		mockMotionPreference(false);
		localStorage.removeItem("asteryggdrasil-theme-mode");
		document.head.innerHTML = '<meta name="theme-color" content="#f5f7fc" />';
		document.documentElement.className = "";
	});

	afterEach(() => {
		document.head.innerHTML = "";
	});

	it("uses the same fallback transition class as AsterDrive while switching theme", async () => {
		const { useThemeStore } = await loadThemeStore();

		useThemeStore.getState().setMode("dark");

		expect(document.documentElement).toHaveClass("dark");
		expect(document.documentElement).toHaveClass("theme-switching");
		expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute(
			"content",
			"#111827",
		);

		vi.advanceTimersByTime(219);
		expect(document.documentElement).toHaveClass("theme-switching");

		vi.advanceTimersByTime(1);
		expect(document.documentElement).not.toHaveClass("theme-switching");
	});

	it("defaults to light when no preference is stored", async () => {
		mockMotionPreference(false);
		vi.mocked(window.matchMedia).mockImplementation((query: string) => ({
			matches: query === "(prefers-color-scheme: dark)",
			media: query,
			onchange: null,
			addEventListener: vi.fn(),
			removeEventListener: vi.fn(),
			addListener: vi.fn(),
			removeListener: vi.fn(),
			dispatchEvent: vi.fn(),
		}));
		const { useThemeStore } = await loadThemeStore();

		expect(useThemeStore.getState().mode).toBe("light");
		expect(useThemeStore.getState().resolvedTheme).toBe("light");
	});

	it("follows the OS color scheme in system mode and reacts to changes", async () => {
		let prefersDark = true;
		let changeListener: ((event: MediaQueryListEvent) => void) | null = null;
		vi.mocked(window.matchMedia).mockImplementation((query: string) => ({
			matches: query === "(prefers-color-scheme: dark)" ? prefersDark : false,
			media: query,
			onchange: null,
			addEventListener: (
				event: string,
				listener: EventListenerOrEventListenerObject,
			) => {
				if (query === "(prefers-color-scheme: dark)" && event === "change") {
					changeListener = listener as (event: MediaQueryListEvent) => void;
				}
			},
			removeEventListener: vi.fn(),
			addListener: vi.fn(),
			removeListener: vi.fn(),
			dispatchEvent: vi.fn(),
		}));
		const { useThemeStore } = await loadThemeStore();

		useThemeStore.getState().setMode("system");

		expect(useThemeStore.getState().mode).toBe("system");
		expect(useThemeStore.getState().resolvedTheme).toBe("dark");
		expect(document.documentElement).toHaveClass("dark");
		expect(localStorage.getItem("asteryggdrasil-theme-mode")).toBe("system");
		expect(changeListener).not.toBeNull();

		prefersDark = false;
		(changeListener as (event: MediaQueryListEvent) => void)({
			matches: false,
		} as MediaQueryListEvent);

		expect(useThemeStore.getState().resolvedTheme).toBe("light");
		expect(document.documentElement).not.toHaveClass("dark");
		expect(document.querySelector('meta[name="theme-color"]')).toHaveAttribute(
			"content",
			"#f5f7fc",
		);
	});

	it("skips animation when the user prefers reduced motion", async () => {
		mockMotionPreference(true);
		const { useThemeStore } = await loadThemeStore();

		useThemeStore.getState().setMode("dark");

		expect(document.documentElement).toHaveClass("dark");
		expect(document.documentElement).not.toHaveClass("theme-switching");
	});
});
