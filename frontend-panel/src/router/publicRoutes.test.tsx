import { render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import InitPage from "@/pages/InitPage";
import { authRoutes } from "@/router/authRoutes";
import { InitializedGate, UninitializedGate } from "@/router/InitGate";
import { publicRoutes } from "@/router/publicRoutes";
import { publicPaths } from "@/router/routePaths";
import { publicElement } from "@/router/routeSuspense";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { useInitStatusStore } from "@/stores/initStatusStore";

const authServiceMock = vi.hoisted(() => ({
	check: vi.fn(),
	me: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	listPublic: vi.fn(),
	startAuthAlias: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("@/services/externalAuthService", () => ({
	externalAuthService: externalAuthServiceMock,
}));

vi.mock("@/pages/InitPage", () => ({
	default: () => <div data-testid="init-page">init route</div>,
}));

vi.mock("@/pages/LoginPage", () => ({
	default: () => <div data-testid="login-page">login route</div>,
}));

vi.mock("@/pages/auth/register-page/RegisterPage", () => ({
	default: () => <div data-testid="register-page">register route</div>,
}));

vi.mock("@/pages/InvitePage", () => ({
	default: () => <div data-testid="invite-page">invite route</div>,
}));

vi.mock("@/pages/ActivateAccountPage", () => ({
	default: () => <div data-testid="activate-account-page">activate route</div>,
}));

vi.mock("@/pages/ResetPasswordPage", () => ({
	default: () => <div data-testid="reset-password-page">reset route</div>,
}));

vi.mock("@/pages/PublicConnectPage", () => ({
	default: () => (
		<div data-testid="public-connect-page">public connect route</div>
	),
}));

vi.mock("@/pages/public-texture-library/PublicTextureLibraryPage", () => ({
	default: () => (
		<div data-testid="public-texture-library-page">texture library route</div>
	),
}));

vi.mock("@/pages/PublicTextureDetailPage", () => ({
	default: () => (
		<div data-testid="public-texture-detail-page">texture detail route</div>
	),
}));

vi.mock("@/pages/TermsPage", () => ({
	default: () => <div data-testid="terms-page">terms route</div>,
}));

vi.mock("@/pages/PrivacyPage", () => ({
	default: () => <div data-testid="privacy-page">privacy route</div>,
}));

const initializedPublicRouteObjects = [...publicRoutes, ...authRoutes];

function renderPublicRoute(path: string) {
	const router = createMemoryRouter(
		[
			{
				path: publicPaths.init,
				element: <UninitializedGate />,
				children: [{ index: true, element: publicElement(<InitPage />) }],
			},
			{
				element: <InitializedGate />,
				children: initializedPublicRouteObjects,
			},
		],
		{ initialEntries: [path] },
	);

	return render(<RouterProvider router={router} />);
}

function setInitializedState(initialized: boolean) {
	useInitStatusStore.setState({
		checking: false,
		error: null,
		initialized,
	});
	authServiceMock.check.mockResolvedValue({ initialized });
}

function setAuthenticatedState() {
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

describe("fixed public routes", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		useInitStatusStore.getState().reset();
		externalAuthServiceMock.listPublic.mockResolvedValue([]);
		externalAuthServiceMock.startAuthAlias.mockResolvedValue({
			authorization_url: "https://example.com/oauth",
		});
		setInitializedState(true);
	});

	it("keeps the fixed public route paths explicit", () => {
		expect(publicRoutes.map((route) => route.path)).toEqual([
			publicPaths.home,
			publicPaths.textureLibrary,
			publicPaths.textureLibraryDetail,
			publicPaths.tos,
			publicPaths.privacy,
		]);
		expect(authRoutes.map((route) => route.path)).toEqual([
			publicPaths.login,
			publicPaths.register,
			publicPaths.activate,
			publicPaths.invite,
			publicPaths.resetPassword,
		]);
		expect(publicRoutes.map((route) => route.path)).not.toContain("/connect");
		// The library is on the landing side, at the addresses earlier releases published.
		expect(publicPaths.textureLibrary).toBe("/textures");
		expect(publicPaths.textureLibraryDetail).toBe("/textures/:textureId");
	});

	it.each([
		[publicPaths.home, "public-connect-page"],
		[publicPaths.textureLibrary, "public-texture-library-page"],
		["/textures/21", "public-texture-detail-page"],
		[publicPaths.tos, "terms-page"],
		[publicPaths.privacy, "privacy-page"],
		[publicPaths.login, "login-page"],
		[publicPaths.register, "register-page"],
		["/app/activate#token=t", "activate-account-page"],
		["/app/invite#token=test-token", "invite-page"],
		[publicPaths.resetPassword, "reset-password-page"],
	])("renders initialized public route %s", async (path, testId) => {
		renderPublicRoute(path);

		expect(await screen.findByTestId(testId)).toBeInTheDocument();
		expect(screen.queryByText("Setup required")).not.toBeInTheDocument();
	});

	it.each([
		publicPaths.home,
		publicPaths.textureLibrary,
		publicPaths.login,
		publicPaths.register,
		publicPaths.resetPassword,
	])("renders %s immediately while the init check is pending", async (path) => {
		useInitStatusStore.setState({
			checking: true,
			error: null,
			initialized: null,
		});

		renderPublicRoute(path);

		expect(
			await screen.findByTestId(
				path === publicPaths.home
					? "public-connect-page"
					: path === publicPaths.textureLibrary
						? "public-texture-library-page"
						: path === publicPaths.register
							? "register-page"
							: path === publicPaths.resetPassword
								? "reset-password-page"
								: "login-page",
			),
		).toBeInTheDocument();
	});

	it("renders init only when the instance is not initialized", async () => {
		setInitializedState(false);

		renderPublicRoute(publicPaths.init);

		expect(await screen.findByTestId("init-page")).toBeInTheDocument();
		expect(
			screen.queryByText("Setup already complete"),
		).not.toBeInTheDocument();
	});

	it.each([
		publicPaths.home,
		publicPaths.textureLibrary,
		"/textures/21",
		publicPaths.tos,
		publicPaths.privacy,
		publicPaths.login,
		publicPaths.register,
		publicPaths.resetPassword,
	])("blocks %s before initialization without redirecting", async (path) => {
		setInitializedState(false);

		renderPublicRoute(path);

		expect(await screen.findByText("Setup required")).toBeInTheDocument();
		expect(screen.getByRole("link", { name: "Start setup" })).toHaveAttribute(
			"href",
			publicPaths.init,
		);
		expect(screen.queryByTestId("public-connect-page")).not.toBeInTheDocument();
		expect(
			screen.queryByTestId("public-texture-library-page"),
		).not.toBeInTheDocument();
		expect(screen.queryByTestId("terms-page")).not.toBeInTheDocument();
		expect(screen.queryByTestId("privacy-page")).not.toBeInTheDocument();
		expect(screen.queryByTestId("login-page")).not.toBeInTheDocument();
	});

	it("blocks init after initialization without redirecting", async () => {
		setInitializedState(true);

		renderPublicRoute(publicPaths.init);

		expect(
			await screen.findByText("Setup already complete"),
		).toBeInTheDocument();
		expect(screen.getByRole("link", { name: "Go to login" })).toHaveAttribute(
			"href",
			publicPaths.login,
		);
		expect(screen.queryByTestId("init-page")).not.toBeInTheDocument();
	});

	it.each([publicPaths.login, publicPaths.register, publicPaths.resetPassword])(
		"blocks guest-only route %s for authenticated users without redirecting",
		async (path) => {
			setAuthenticatedState();

			renderPublicRoute(path);

			expect(await screen.findByText("Already signed in")).toBeInTheDocument();
			expect(
				screen.getByRole("link", { name: "Open personal space" }),
			).toHaveAttribute("href", "/app/account");
			expect(screen.queryByTestId("login-page")).not.toBeInTheDocument();
		},
	);

	it("keeps the root public connect page reachable for authenticated users", async () => {
		setAuthenticatedState();

		renderPublicRoute(publicPaths.home);

		expect(
			await screen.findByTestId("public-connect-page"),
		).toBeInTheDocument();
		expect(screen.queryByText("Already signed in")).not.toBeInTheDocument();
	});

	it("treats stale auth as an auth boundary on login/register", async () => {
		authServiceMock.me.mockImplementation(() => new Promise(() => undefined));
		useAuthStore.setState({
			checking: true,
			error: null,
			expiresAt: Date.now() + 60_000,
			isAdmin: false,
			isAuthStale: true,
			isAuthenticated: false,
			user: null,
		});

		renderPublicRoute(publicPaths.login);

		expect(await screen.findByText("Loading")).toBeInTheDocument();
		expect(screen.queryByTestId("login-page")).not.toBeInTheDocument();
	});
});
