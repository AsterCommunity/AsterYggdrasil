import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "@/App";

const mockState = vi.hoisted(() => ({
	authState: {
		checking: false,
		isAuthenticated: false,
		user: null as { role?: string } | null,
		bootstrap: vi.fn(),
	},
	configLoad: vi.fn(),
	initConfigRuntime: vi.fn(),
	initThemeRuntime: vi.fn(),
	initCheck: vi.fn(),
	scheduleLocaleWarmup: vi.fn(),
	warmupRouteChunks: vi.fn(),
}));

vi.mock("react-router-dom", () => ({
	RouterProvider: () => <div data-testid="router-provider" />,
}));

vi.mock("sonner", () => ({
	Toaster: () => <div data-testid="toaster" />,
}));

vi.mock("@/hooks/usePwaUpdate", () => ({
	usePwaUpdate: vi.fn(),
}));

vi.mock("@/i18n", () => ({
	i18next: { dir: () => "ltr" },
	scheduleLocaleWarmup: () => mockState.scheduleLocaleWarmup(),
}));

vi.mock("@/router", () => ({
	router: {},
}));

vi.mock("@/lib/pwaWarmup", () => ({
	warmupRouteChunks: (...args: unknown[]) =>
		mockState.warmupRouteChunks(...args),
}));

vi.mock("@/stores/authStore", () => {
	const useAuthStore = Object.assign(
		(selector: (state: typeof mockState.authState) => unknown) =>
			selector(mockState.authState),
		{
			getState: () => mockState.authState,
			setState: (patch: Partial<typeof mockState.authState>) => {
				Object.assign(mockState.authState, patch);
			},
		},
	);
	return { useAuthStore };
});

vi.mock("@/stores/frontendConfigStore", () => ({
	initFrontendConfigRuntime: () => mockState.initConfigRuntime(),
	useFrontendConfigStore: {
		getState: () => ({ load: mockState.configLoad }),
	},
}));

vi.mock("@/stores/themeStore", () => ({
	initThemeRuntime: () => mockState.initThemeRuntime(),
}));

vi.mock("@/stores/initStatusStore", () => ({
	useInitStatusStore: {
		getState: () => ({ check: mockState.initCheck }),
	},
}));

function renderAppAt(path: string) {
	window.history.replaceState({}, "", path);
	return render(<App />);
}

async function expectDeferredStartupLoaded() {
	await waitFor(() => {
		expect(mockState.configLoad).toHaveBeenCalledTimes(1);
		expect(mockState.initConfigRuntime).toHaveBeenCalledTimes(1);
		expect(mockState.initThemeRuntime).toHaveBeenCalledTimes(1);
		expect(mockState.initCheck).toHaveBeenCalledTimes(1);
		expect(mockState.scheduleLocaleWarmup).toHaveBeenCalledTimes(1);
	});
}

describe("App startup", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		mockState.authState.checking = false;
		mockState.authState.isAuthenticated = false;
		mockState.authState.user = null;
		mockState.authState.bootstrap.mockResolvedValue(undefined);
		mockState.configLoad.mockResolvedValue(undefined);
		mockState.initCheck.mockResolvedValue(undefined);
	});

	afterEach(() => {
		window.history.replaceState({}, "", "/");
	});

	it.each([
		"/",
		"/textures",
		"/textures/21",
		"/tos",
		"/privacy",
		"/app/login",
		"/app/register",
		"/app/activate",
		"/app/invite",
		"/app/reset-password",
		"/app/external-auth/confirm-email",
		"/app/init",
	])(
		"renders %s immediately without the initial auth bootstrap",
		async (path) => {
			renderAppAt(path);

			expect(screen.getByTestId("router-provider")).toBeInTheDocument();
			expect(mockState.authState.bootstrap).not.toHaveBeenCalled();
			await expectDeferredStartupLoaded();
			expect(mockState.authState.bootstrap).not.toHaveBeenCalled();
		},
	);

	it.each(["/app/account", "/app/admin", "/app/external-auth/link"])(
		"boots the session on protected route %s",
		async (path) => {
			renderAppAt(path);

			expect(screen.getByTestId("router-provider")).toBeInTheDocument();
			await waitFor(() => {
				expect(mockState.authState.bootstrap).toHaveBeenCalledTimes(1);
			});
			await expectDeferredStartupLoaded();
		},
	);
});
