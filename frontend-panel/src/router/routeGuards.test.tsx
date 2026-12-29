import { fireEvent, render, screen } from "@testing-library/react";
import {
	createMemoryRouter,
	MemoryRouter,
	Outlet,
	Route,
	RouterProvider,
	Routes,
} from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { AdminOnlyGate } from "@/router/AdminOnlyGate";
import { AuthenticatedGate } from "@/router/AuthenticatedGate";
import { GuestOnlyGate } from "@/router/GuestOnlyGate";
import { InitializedGate } from "@/router/InitGate";
import { useInitStatusStore } from "@/stores/initStatusStore";
import { deferred } from "@/test/deferred";

const authState = vi.hoisted(() => ({
	checking: false,
	canAccessAdminShell: false,
	errorCode: null as string | null,
	hasPermissionId: vi.fn(),
	bootstrap: vi.fn(),
	isAdmin: false,
	isAuthenticated: false,
	isAuthStale: false,
	bootOffline: false,
	operatorScopes: [] as string[],
	user: null as { must_change_password?: boolean; role?: string } | null,
}));

const authServiceMock = vi.hoisted(() => ({
	check: vi.fn(),
}));

// Undefined by default so every plain gate test resolves immediately; area
// locale tests swap in a deferred to control the gate's waiting state.
const i18nMock = vi.hoisted(() => ({
	pending: null as null | {
		promise: Promise<void>;
		resolve: () => void;
		reject: (error: unknown) => void;
	},
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("@/stores/authStore", () => ({
	useAuthStore: (selector: (state: typeof authState) => unknown) =>
		selector(authState),
}));

vi.mock("@/i18n", async (importOriginal) => {
	const actual = await importOriginal<typeof import("@/i18n")>();
	return {
		...actual,
		ensureLocaleFilesForArea: () =>
			i18nMock.pending?.promise ?? Promise.resolve(),
	};
});

function renderAuthenticatedRoute(initialEntry: string) {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route element={<AuthenticatedGate />}>
					<Route path="/app/account" element={<div>account route</div>} />
					<Route
						path="/app/force-password-change"
						element={<div>force route</div>}
					/>
				</Route>
				<Route path="/app/login" element={<div>login route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

function renderAdminRoute(initialEntry = "/app/admin") {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route path="/app/admin" element={<AdminOnlyGate />}>
					<Route index element={<div>admin route</div>} />
					<Route path="users" element={<div>admin users route</div>} />
					<Route
						path="user-groups"
						element={<div>admin user groups route</div>}
					/>
					<Route
						path="texture-library/:textureId"
						element={<div>admin texture detail route</div>}
					/>
					<Route
						path="minecraft-profiles/:uuid"
						element={<div>admin profile route</div>}
					/>
					<Route path="settings" element={<div>admin settings route</div>} />
					<Route
						path="yggdrasil-forwarding"
						element={<div>admin forwarding route</div>}
					/>
				</Route>
				<Route
					path="/app/force-password-change"
					element={<div>force route</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

function renderGuestRoute() {
	return render(
		<MemoryRouter initialEntries={["/app/login"]}>
			<Routes>
				<Route path="/app/login" element={<GuestOnlyGate />}>
					<Route index element={<div>login route</div>} />
				</Route>
			</Routes>
		</MemoryRouter>,
	);
}

function resetAuthState() {
	authState.checking = false;
	authState.canAccessAdminShell = false;
	authState.errorCode = null;
	i18nMock.pending = null;
	authState.hasPermissionId.mockReset();
	authState.hasPermissionId.mockImplementation((scope: string) =>
		authState.operatorScopes.includes(scope),
	);
	authState.bootstrap.mockReset();
	authState.bootstrap.mockResolvedValue(undefined);
	authState.isAdmin = false;
	authState.isAuthenticated = false;
	authState.isAuthStale = false;
	authState.bootOffline = false;
	authState.operatorScopes = [];
	authState.user = null;
}

function resetInitStatus() {
	authServiceMock.check.mockReset();
	authServiceMock.check.mockResolvedValue({ initialized: true });
	useInitStatusStore.getState().reset();
}

describe("route guards", () => {
	beforeEach(() => {
		resetAuthState();
		resetInitStatus();
	});

	it("renders protected content for authenticated users without forced password change", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: false, role: "user" };

		renderAuthenticatedRoute("/app/account");

		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("redirects protected routes to force password change when required", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: true, role: "user" };

		renderAuthenticatedRoute("/app/account");

		expect(await screen.findByText("force route")).toBeInTheDocument();
		expect(screen.queryByText("account route")).not.toBeInTheDocument();
	});

	it("allows the forced password change route itself", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: true, role: "user" };

		renderAuthenticatedRoute("/app/force-password-change");

		expect(await screen.findByText("force route")).toBeInTheDocument();
	});

	it("redirects admin routes while forced password change is required", async () => {
		authState.isAdmin = true;
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.user = { must_change_password: true, role: "admin" };

		renderAdminRoute();

		expect(await screen.findByText("force route")).toBeInTheDocument();
		expect(screen.queryByText("admin route")).not.toBeInTheDocument();
	});

	it("allows operator admin routes when the matching scope is present", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.operatorScopes = [
			"com.astercosm.yggdrasil.permission.admin.overview",
		];
		authState.user = { must_change_password: false, role: "operator" };

		renderAdminRoute();

		expect(await screen.findByText("admin route")).toBeInTheDocument();
	});

	it("blocks operator admin routes when the matching scope is missing", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.operatorScopes = [
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		];
		authState.user = { must_change_password: false, role: "operator" };

		renderAdminRoute("/app/admin/users");

		expect(
			await screen.findByText("Admin access required"),
		).toBeInTheDocument();
		expect(screen.queryByText("admin users route")).not.toBeInTheDocument();
	});

	it("allows operator user groups page with users scope", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.operatorScopes = [
			"com.astercosm.yggdrasil.permission.admin.users",
		];
		authState.user = { must_change_password: false, role: "operator" };

		renderAdminRoute("/app/admin/user-groups");

		expect(
			await screen.findByText("admin user groups route"),
		).toBeInTheDocument();
	});

	it("allows operator texture detail routes with texture library scope", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.operatorScopes = [
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		];
		authState.user = { must_change_password: false, role: "operator" };

		renderAdminRoute("/app/admin/texture-library/8");

		expect(
			await screen.findByText("admin texture detail route"),
		).toBeInTheDocument();
	});

	it("allows operator minecraft profile detail routes with profiles scope", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.operatorScopes = [
			"com.astercosm.yggdrasil.permission.admin.profiles",
		];
		authState.user = { must_change_password: false, role: "operator" };

		renderAdminRoute("/app/admin/minecraft-profiles/profile-uuid");

		expect(await screen.findByText("admin profile route")).toBeInTheDocument();
	});

	it.each([
		["/app/admin/settings", "admin settings route"],
		["/app/admin/yggdrasil-forwarding", "admin forwarding route"],
	])(
		"keeps operators out of %s whatever scopes they hold",
		async (path, content) => {
			authState.canAccessAdminShell = true;
			authState.isAuthenticated = true;
			authState.operatorScopes = [
				"com.astercosm.yggdrasil.permission.admin.users",
				// A scope no longer granted, as a stale session cache might still list it.
				"com.astercosm.yggdrasil.permission.admin.settings",
			];
			authState.user = { must_change_password: false, role: "operator" };

			renderAdminRoute(path);

			expect(
				await screen.findByText("Admin access required"),
			).toBeInTheDocument();
			expect(screen.queryByText(content)).not.toBeInTheDocument();
		},
	);

	it("waits for the deferred admin locale files before rendering admin routes", async () => {
		authState.canAccessAdminShell = true;
		authState.isAuthenticated = true;
		authState.isAdmin = true;
		authState.user = { must_change_password: false, role: "admin" };
		i18nMock.pending = deferred<void>();

		renderAdminRoute("/app/admin");

		expect(screen.queryByText("admin route")).not.toBeInTheDocument();
		i18nMock.pending.resolve();
		expect(await screen.findByText("admin route")).toBeInTheDocument();
	});

	it("points authenticated guest-only pages to password change when required", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: true, role: "user" };

		renderGuestRoute();

		expect(
			await screen.findByText("Password change required"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: "Change password" }),
		).toHaveAttribute("href", "/app/force-password-change");
		expect(screen.queryByText("login route")).not.toBeInTheDocument();
	});
});

describe("route guards: init gate", () => {
	beforeEach(() => {
		resetAuthState();
		resetInitStatus();
	});

	it("shows setup required state before initialization", async () => {
		// InitializedGate is a pure store projection; the app-level bootstrap
		// owns the check, so the guard test presets the resolved state.
		useInitStatusStore.setState({ checking: false, initialized: false });
		const router = createMemoryRouter(
			[
				{
					element: <InitializedGate />,
					children: [
						{
							path: "/app/register",
							element: <div>register-route</div>,
						},
					],
				},
				{ path: "/app/init", element: <div>init-route</div> },
			],
			{ initialEntries: ["/app/register"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("Setup required")).toBeInTheDocument();
		expect(screen.getByRole("link", { name: "Start setup" })).toHaveAttribute(
			"href",
			"/app/init",
		);
		expect(screen.queryByText("register-route")).not.toBeInTheDocument();
		expect(screen.queryByText("init-route")).not.toBeInTheDocument();
	});

	it("renders the route immediately while the init check is still pending", async () => {
		useInitStatusStore.setState({ checking: true, initialized: null });
		const router = createMemoryRouter(
			[
				{
					element: <InitializedGate />,
					children: [
						{
							path: "/app/login",
							element: <div>login-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/login"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("login-route")).toBeInTheDocument();
		expect(screen.queryByText("Loading")).not.toBeInTheDocument();
	});
});

describe("route guards: authenticated gate", () => {
	beforeEach(() => {
		resetAuthState();
		resetInitStatus();
	});

	it("sends unauthenticated deep links to login with a return target", async () => {
		const router = createMemoryRouter(
			[
				{
					element: <AuthenticatedGate />,
					children: [
						{
							path: "/app/account/wardrobe",
							element: <Outlet />,
						},
					],
				},
				{ path: "/app/login", element: <div>login-route</div> },
			],
			{ initialEntries: ["/app/account/wardrobe?tab=capes"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("login-route")).toBeInTheDocument();
		expect(router.state.location.search).toBe(
			`?next=${encodeURIComponent("/app/account/wardrobe?tab=capes")}`,
		);
	});

	it("starts session hydration when a protected gate is reached with checking still pending", async () => {
		authState.checking = true;

		renderAuthenticatedRoute("/app/account");

		expect(authState.bootstrap).toHaveBeenCalledTimes(1);
	});

	it("shows network error state for protected routes when auth hydration cannot reach the server", async () => {
		authState.errorCode = "network_error";
		// The gate renders from isAuthStale/errorCode, not from the hydrate
		// result; the mock resolves because `void hydrate()` has no catch, and
		// a rejected mock would surface as an unhandled promise rejection.
		authState.bootstrap.mockResolvedValue(undefined);
		authState.isAuthStale = true;
		const router = createMemoryRouter(
			[
				{
					element: <AuthenticatedGate />,
					children: [
						{
							path: "/app/account",
							element: <Outlet />,
						},
					],
				},
				{ path: "/app/login", element: <div>login-route</div> },
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("Connection lost")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Retry connection" }),
		).toBeInTheDocument();
		expect(screen.queryByText("Login required")).not.toBeInTheDocument();
		expect(screen.queryByText("login-route")).not.toBeInTheDocument();
	});

	it("shows the unreachable-server state when boot fails with no cached session", async () => {
		authState.bootOffline = true;
		authState.bootstrap.mockResolvedValue(undefined);
		const router = createMemoryRouter(
			[
				{
					element: <AuthenticatedGate />,
					children: [
						{
							path: "/app/account",
							element: <Outlet />,
						},
					],
				},
				{ path: "/app/login", element: <div>login-route</div> },
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(
			await screen.findByText("Cannot reach the server"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Retry connection" }),
		).toBeInTheDocument();
		// The login escape hatch mirrors Drive's boot fallback affordance.
		expect(
			screen.getByRole("link", { name: "Go to login anyway" }),
		).toHaveAttribute("href", "/app/login");
		expect(screen.queryByText("Connection lost")).not.toBeInTheDocument();
		expect(screen.queryByText("Login required")).not.toBeInTheDocument();

		// The gate hydrates on mount; assert the click adds one more call.
		authState.bootstrap.mockClear();
		fireEvent.click(screen.getByRole("button", { name: "Retry connection" }));
		expect(authState.bootstrap).toHaveBeenCalledTimes(1);
	});

	it("waits for the deferred account locale files before rendering the area", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: false, role: "user" };
		i18nMock.pending = deferred<void>();

		renderAuthenticatedRoute("/app/account");

		expect(screen.queryByText("account route")).not.toBeInTheDocument();
		i18nMock.pending.resolve();
		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("shows a retryable error state when the deferred locale load fails", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: false, role: "user" };
		i18nMock.pending = deferred<void>();

		renderAuthenticatedRoute("/app/account");

		i18nMock.pending.reject(new Error("locale module unavailable"));
		// A failed load must not mount the area with missing copy; the error
		// state exposes a retry that re-runs the area loader.
		expect(
			await screen.findByText("Content failed to load"),
		).toBeInTheDocument();
		expect(screen.queryByText("account route")).not.toBeInTheDocument();

		// The retry re-runs the area loader; hand it a fresh resolved attempt
		// before clicking so the re-triggered effect reads the new gate.
		const retryGate = deferred<void>();
		retryGate.resolve();
		i18nMock.pending = retryGate;
		fireEvent.click(screen.getByRole("button", { name: "Retry" }));
		expect(await screen.findByText("account route")).toBeInTheDocument();
	});
});

describe("route guards: guest-only gate", () => {
	beforeEach(() => {
		resetAuthState();
		resetInitStatus();
	});

	it("shows already signed in state on guest-only routes", async () => {
		authState.isAuthenticated = true;
		authState.user = { must_change_password: false, role: "user" };

		const router = createMemoryRouter(
			[
				{
					path: "/app/login",
					element: <GuestOnlyGate />,
					children: [{ index: true, element: <div>login-route</div> }],
				},
				{
					path: "/app/register",
					element: <GuestOnlyGate />,
					children: [{ index: true, element: <div>register-route</div> }],
				},
				{ path: "/app/account", element: <div>account-route</div> },
			],
			{ initialEntries: ["/app/register"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("Already signed in")).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: "Open personal space" }),
		).toHaveAttribute("href", "/app/account");
		expect(screen.queryByText("account-route")).not.toBeInTheDocument();
		expect(screen.queryByText("login-route")).not.toBeInTheDocument();
		expect(screen.queryByText("register-route")).not.toBeInTheDocument();
	});

	it("does not block the login route with an auth check for anonymous visitors", async () => {
		authState.checking = true;

		const router = createMemoryRouter(
			[
				{
					path: "/app/login",
					element: <GuestOnlyGate />,
					children: [{ index: true, element: <div>login-route</div> }],
				},
			],
			{ initialEntries: ["/app/login"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("login-route")).toBeInTheDocument();
		expect(authState.bootstrap).not.toHaveBeenCalled();
	});
});
