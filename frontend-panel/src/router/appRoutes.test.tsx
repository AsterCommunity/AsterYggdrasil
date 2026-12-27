import { render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { appRoutes } from "@/router";
import {
	isAppPath,
	loginPathWithReturn,
	safeReturnTo,
} from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";
import { useInitStatusStore } from "@/stores/initStatusStore";

const authServiceMock = vi.hoisted(() => ({ check: vi.fn(), me: vi.fn() }));

vi.mock("@/services/authService", () => ({ authService: authServiceMock }));

vi.mock("@/components/shell/AppShell", async () => {
	const { Outlet } = await import("react-router-dom");
	return { AppShell: () => <Outlet /> };
});

vi.mock("@/pages/PublicConnectPage", () => ({
	default: () => <div data-testid="public-home">public home</div>,
}));

vi.mock("@/pages/LoginPage", () => ({
	default: () => <div data-testid="login-page">login</div>,
}));

vi.mock("@/pages/account/AccountOverviewPage", () => ({
	default: () => <div data-testid="account-home">account</div>,
}));

const landingMock = vi.hoisted(() => ({
	goToLandingPage: vi.fn(),
}));

vi.mock("@/lib/landing", () => landingMock);

vi.mock("@/pages/public-texture-library/PublicTextureLibraryPage", () => ({
	default: () => <div data-testid="library">library</div>,
}));

vi.mock("@/pages/PublicTextureDetailPage", () => ({
	default: () => <div data-testid="library-detail">library detail</div>,
}));

vi.mock("@/pages/account/texture-wardrobe-page/TextureWardrobePage", () => ({
	default: () => <div data-testid="wardrobe">wardrobe</div>,
}));

function renderAt(path: string) {
	const router = createMemoryRouter(appRoutes, { initialEntries: [path] });
	render(<RouterProvider router={router} />);
	return router;
}

function signIn() {
	const user = {
		id: 7,
		username: "alex",
		email: "alex@example.com",
		role: "user",
		status: "active",
	} as const;
	useAuthStore.setState({
		checking: false,
		error: null,
		expiresAt: Date.now() + 60_000,
		isAdmin: false,
		isAuthStale: false,
		isAuthenticated: true,
		user,
	});
	authServiceMock.me.mockResolvedValue(user);
}

describe("app route tree", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useInitStatusStore.setState({
			checking: false,
			error: null,
			initialized: true,
		});
		authServiceMock.check.mockResolvedValue({ initialized: true });
	});

	it("renders the public home at / (the built-in landing page)", async () => {
		renderAt("/");
		expect(await screen.findByTestId("public-home")).toBeInTheDocument();
	});

	it.each([
		["/textures", "library"],
		["/textures/21", "library-detail"],
	])(
		"renders the texture library at %s (the built-in landing side)",
		async (path, testId) => {
			const router = renderAt(path);
			expect(await screen.findByTestId(testId)).toBeInTheDocument();
			expect(router.state.location.pathname).toBe(path);
		},
	);

	it.each(["/account", "/admin/users", "/nope"])(
		"sends unknown non-app path %s to the landing home",
		async (path) => {
			const router = renderAt(path);
			expect(await screen.findByTestId("public-home")).toBeInTheDocument();
			expect(router.state.location.pathname).toBe("/");
		},
	);

	// The library is not an app page: its former unreleased app address is an unknown app path.
	it.each([
		"/app",
		"/app/unknown",
		"/app/account/nope/deeper",
		"/app/textures",
		"/app/textures/21",
	])("sends app path %s to the app home", async (path) => {
		signIn();
		const router = renderAt(path);
		expect(await screen.findByTestId("account-home")).toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/account");
	});

	it("sends signed-out deep links to login and back after signing in", async () => {
		const router = renderAt("/app/account/wardrobe");
		expect(await screen.findByTestId("login-page")).toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/login");
		expect(router.state.location.search).toBe(
			`?next=${encodeURIComponent("/app/account/wardrobe")}`,
		);
	});

	it("keeps a still-unverified cached session on the login page", async () => {
		signIn();
		useAuthStore.setState({ checking: true, isAuthStale: true });
		authServiceMock.me.mockImplementation(() => new Promise(() => undefined));
		const router = renderAt(
			`/app/login?next=${encodeURIComponent("/app/tos")}`,
		);
		// The guard keeps its pre-existing state instead of following `next`.
		expect(await screen.findByText("Already signed in")).toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/login");
	});

	it("leaves the login page for a texture library page with a full document load", async () => {
		signIn();
		const router = renderAt(
			`/app/login?next=${encodeURIComponent("/textures/21")}`,
		);
		await waitFor(() =>
			expect(landingMock.goToLandingPage).toHaveBeenCalledWith("/textures/21"),
		);
		// The server decides the library page by the landing mode; the app never renders it here.
		expect(screen.queryByTestId("library-detail")).not.toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/login");
	});

	it("returns signed-in visitors of the login page to the requested app path", async () => {
		signIn();
		const router = renderAt(
			`/app/login?next=${encodeURIComponent("/app/account/wardrobe")}`,
		);
		expect(await screen.findByTestId("wardrobe")).toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/account/wardrobe");
		expect(landingMock.goToLandingPage).not.toHaveBeenCalled();
	});
});

describe("app path detection", () => {
	it("matches only routes inside the /app service-worker scope", () => {
		for (const pathname of [
			"/app",
			"/app/",
			"/app/login",
			"/app/account/wardrobe",
		]) {
			expect(isAppPath(pathname)).toBe(true);
		}
		for (const pathname of [
			"/",
			"/textures",
			"/textures/21",
			"/application",
			"/app2/login",
		]) {
			expect(isAppPath(pathname)).toBe(false);
		}
	});
});

describe("post-login return targets", () => {
	it("accepts only paths inside the app or the texture library", () => {
		expect(safeReturnTo("/app/account/wardrobe?x=1")).toBe(
			"/app/account/wardrobe?x=1",
		);
		for (const value of ["/textures", "/textures/21", "/textures?tag=3"]) {
			expect(safeReturnTo(value)).toBe(value);
		}
		// Dot segments are only rejected in the path, not in the query.
		expect(safeReturnTo("/textures?q=..")).toBe("/textures?q=..");
		for (const value of [
			null,
			"",
			"/",
			"/account",
			"//evil.example/app",
			"https://evil.example/app",
			"/app\\..\\x",
			"/app/login",
			"/app/login?next=/app",
			"/application",
			"/app/../tos",
			"/app/./account/../../x",
			"/app/%2e%2e/privacy",
			"/app/%2E./privacy",
			"/app/.%2e/privacy",
			"/app/login#retry",
			"/app/login/",
			"/app/LOGIN",
			"//evil.example/textures",
			"https://evil.example/textures",
			"/texturesX",
			"/textures-x/1",
			"/textures/../app",
			"/textures/../../evil",
			"/textures/%2e%2e/app",
			"/textures%2F..",
			"/textures%2f%2fevil.example",
			"/%2F%2Fevil.example",
			"/textures\\..\\app",
		]) {
			expect(safeReturnTo(value)).toBe("/app/account");
		}
	});

	it("omits the return target when it is the default home", () => {
		expect(loginPathWithReturn("/app/account")).toBe("/app/login");
		expect(loginPathWithReturn("/app/tos")).toBe(
			`/app/login?next=${encodeURIComponent("/app/tos")}`,
		);
		expect(loginPathWithReturn("/textures/21")).toBe(
			`/app/login?next=${encodeURIComponent("/textures/21")}`,
		);
	});
});
