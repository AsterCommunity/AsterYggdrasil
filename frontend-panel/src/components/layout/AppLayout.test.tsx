import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { createMemoryRouter, Link, RouterProvider } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AppLayout } from "@/components/layout/AppLayout";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { useInitStatusStore } from "@/stores/initStatusStore";
import { setAuthenticatedUser } from "@/test/authState";
import { createAuthUser } from "@/test/fixtures";

const authServiceMock = vi.hoisted(() => ({
	logout: vi.fn(),
	me: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
	warning: vi.fn(),
}));

const goToLandingPageMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/landing", () => ({ goToLandingPage: goToLandingPageMock }));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

const DESKTOP_SIDEBAR_STORAGE_KEY = "asteryggdrasil-desktop-sidebar-expanded";

function matchMediaResult(query: string, matches: boolean) {
	return {
		matches,
		media: query,
		onchange: null,
		addEventListener: vi.fn(),
		removeEventListener: vi.fn(),
		addListener: vi.fn(),
		removeListener: vi.fn(),
		dispatchEvent: vi.fn(),
	};
}

function mockXlViewport(matches: boolean) {
	vi.mocked(window.matchMedia).mockImplementation((query: string) =>
		matchMediaResult(query, query === "(min-width: 1280px)" && matches),
	);
}

describe("AppLayout", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		useInitStatusStore.getState().reset();
		authServiceMock.me.mockRejectedValue(new Error("unauthenticated"));
		authServiceMock.logout.mockResolvedValue(undefined);
	});

	it("switches sidebar zones without navigating away from the current page", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "true");

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/admin/settings",
							element: <div>admin-settings-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/admin/settings"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("admin-settings-route")).toBeInTheDocument();
		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		) as HTMLElement;
		const sidebarNav = sidebar.querySelector("nav") as HTMLElement;
		expect(sidebarNav).toBeTruthy();

		const adminLinks = within(sidebarNav).getAllByRole("link");
		expect(adminLinks.map((link) => link.getAttribute("href"))).toEqual([
			"/app/admin",
			"/app/admin/users",
			"/app/admin/user-groups",
			"/app/admin/minecraft-profiles",
			"/app/admin/external-auth",
			"/app/admin/texture-library",
			"/app/admin/texture-library/reviews",
			"/app/admin/texture-library/reports",
			"/app/admin/texture-library/tags",
			"/app/admin/yggdrasil-forwarding",
			"/app/admin/tasks",
			"/app/admin/audit",
			"/app/admin/settings",
			"/app/admin/about",
		]);
		for (const link of adminLinks) {
			expect(link.className).not.toContain("translate-y");
		}
		expect(
			within(sidebar).getByRole("button", { name: "Admin" }),
		).toHaveAttribute("aria-pressed", "true");

		fireEvent.click(within(sidebar).getByRole("button", { name: "Personal" }));

		expect(
			within(sidebarNav)
				.getAllByRole("link")
				.map((link) => link.getAttribute("href")),
		).toEqual([
			"/app/account",
			"/app/account/profiles",
			"/app/account/wardrobe",
			"/textures",
			"/app/account/settings",
			"/app/account/audit",
			"/app/account/help",
		]);
		expect(within(sidebarNav).getByText("Workspace")).toBeVisible();
		expect(screen.getByText("admin-settings-route")).toBeInTheDocument();
		expect(
			within(sidebar).getByRole("button", { name: "Personal" }),
		).toHaveAttribute("aria-pressed", "true");

		fireEvent.click(within(sidebar).getByRole("button", { name: "Admin" }));
		expect(
			within(sidebarNav).getByRole("link", { name: "Users" }),
		).toHaveAttribute("href", "/app/admin/users");
	});

	it("hides the sidebar zone switcher for plain accounts", async () => {
		setAuthenticatedUser();
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>account-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		) as HTMLElement;
		expect(
			within(sidebar).queryByRole("button", { name: "Admin" }),
		).not.toBeInTheDocument();
	});

	it("offers the admin zone to operators with matching scopes", async () => {
		setAuthenticatedUser(
			createAuthUser({
				role: "operator",
				operator_scopes: ["com.astercosm.yggdrasil.permission.admin.users"],
			}),
			{ isAdmin: false },
		);
		useAuthStore.setState({
			operatorScopes: ["com.astercosm.yggdrasil.permission.admin.users"],
		});
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "true");
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>account-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		) as HTMLElement;
		fireEvent.click(within(sidebar).getByRole("button", { name: "Admin" }));

		const sidebarNav = sidebar.querySelector("nav") as HTMLElement;
		expect(
			within(sidebarNav).getByRole("link", { name: "Users" }),
		).toHaveAttribute("href", "/app/admin/users");
		expect(
			within(sidebarNav).queryByRole("link", { name: "Settings" }),
		).not.toBeInTheDocument();
		expect(screen.getByText("account-route")).toBeInTheDocument();
	});

	it("shows and clears the external login success redirect toast", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout scope="account" />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account?auth_redirect=login_success&kept=1"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("Welcome back"),
		);
		expect(router.state.location.pathname).toBe("/app/account");
		expect(router.state.location.search).toBe("?kept=1");
	});

	it("shows and clears the external account linked redirect toast", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout scope="account" />,
					children: [
						{
							path: "/app/account/wardrobe",
							element: <div>wardrobe-route</div>,
						},
					],
				},
			],
			{
				initialEntries: [
					"/app/account/wardrobe?auth_redirect=external_auth_linked#skins",
				],
			},
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("wardrobe-route")).toBeInTheDocument();
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("External account linked"),
		);
		expect(router.state.location.pathname).toBe("/app/account/wardrobe");
		expect(router.state.location.search).toBe("");
		expect(router.state.location.hash).toBe("#skins");
	});

	it("defaults the desktop sidebar to collapsed below xl and expanded at xl", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(false);
		const compactRouter = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>compact-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		const { unmount } = render(<RouterProvider router={compactRouter} />);

		expect(await screen.findByText("compact-route")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "collapsed");

		unmount();
		mockXlViewport(true);
		const expandedRouter = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>expanded-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={expandedRouter} />);

		expect(await screen.findByText("expanded-route")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "expanded");
	});

	it("toggles and persists the desktop sidebar preference", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(true);
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>account-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		);
		expect(sidebar).toHaveAttribute("data-state", "expanded");

		fireEvent.click(
			screen.getByRole("button", { name: "Collapse navigation" }),
		);

		expect(sidebar).toHaveAttribute("data-state", "collapsed");
		expect(localStorage.getItem(DESKTOP_SIDEBAR_STORAGE_KEY)).toBe("false");
		expect(
			screen.getByRole("button", { name: "Expand navigation" }),
		).toHaveAttribute("aria-pressed", "false");

		fireEvent.click(screen.getByRole("button", { name: "Expand navigation" }));

		expect(sidebar).toHaveAttribute("data-state", "expanded");
		expect(localStorage.getItem(DESKTOP_SIDEBAR_STORAGE_KEY)).toBe("true");
		expect(
			screen.getByRole("button", { name: "Collapse navigation" }),
		).toHaveAttribute("aria-pressed", "true");
	});

	it("keeps a collapsed desktop sidebar when navigating from account to admin", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(true);
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "false");
		const router = createMemoryRouter(
			[
				{
					path: "/app/account",
					element: <AppLayout key="account" scope="account" />,
					children: [{ index: true, element: <div>account-route</div> }],
				},
				{
					path: "/app/admin/users",
					element: <AppLayout key="admin" scope="admin" />,
					children: [{ index: true, element: <div>admin-users-route</div> }],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const accountSidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		);
		expect(accountSidebar).toHaveAttribute("data-state", "collapsed");

		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		) as HTMLElement;
		expect(
			within(sidebar).queryByRole("button", { name: "Admin" }),
		).not.toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Expand navigation" }));
		fireEvent.click(within(sidebar).getByRole("button", { name: "Admin" }));
		expect(screen.getByText("account-route")).toBeInTheDocument();
		fireEvent.click(
			screen.getByRole("button", { name: "Collapse navigation" }),
		);
		expect(
			within(sidebar).queryByRole("button", { name: "Admin" }),
		).not.toBeInTheDocument();
		fireEvent.click(within(sidebar).getByRole("link", { name: "Users" }));

		expect(await screen.findByText("admin-users-route")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "collapsed");
	});

	it("resets page scroll when navigating between admin detail pages", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		const scrollTo = vi.mocked(window.scrollTo);
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout scope="admin" />,
					children: [
						{
							path: "/app/admin/users/1",
							element: (
								<div>
									admin-user-detail-route
									<Link to="/app/admin/minecraft-profiles/16eb7a7fa2124230959738ebe4e1b2d0">
										open-minecraft-profile
									</Link>
								</div>
							),
						},
						{
							path: "/app/admin/minecraft-profiles/:uuid",
							element: (
								<div>
									admin-minecraft-profile-route
									<Link to="/app/admin/users/1">open-user-detail</Link>
								</div>
							),
						},
					],
				},
			],
			{ initialEntries: ["/app/admin/users/1"] },
		);

		render(<RouterProvider router={router} />);

		expect(
			await screen.findByText("admin-user-detail-route"),
		).toBeInTheDocument();
		expect(scrollTo).not.toHaveBeenCalled();
		const main = document.querySelector("main") as HTMLElement;
		expect(main).toHaveClass("overflow-y-auto");
		expect(main).toHaveClass("min-h-0");
		main.scrollTop = 320;

		fireEvent.click(
			screen.getByRole("link", { name: "open-minecraft-profile" }),
		);

		expect(
			await screen.findByText("admin-minecraft-profile-route"),
		).toBeInTheDocument();
		expect(main.scrollTop).toBe(0);
		expect(scrollTo).toHaveBeenLastCalledWith({
			top: 0,
			left: 0,
			behavior: "auto",
		});

		scrollTo.mockClear();
		fireEvent.click(screen.getByRole("link", { name: "open-user-detail" }));

		expect(
			await screen.findByText("admin-user-detail-route"),
		).toBeInTheDocument();
		expect(scrollTo).toHaveBeenLastCalledWith({
			top: 0,
			left: 0,
			behavior: "auto",
		});
	});

	it("loads a stored desktop sidebar preference across a remount", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(true);
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "false");
		const collapsedRouter = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>stored-collapsed-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		const { unmount } = render(<RouterProvider router={collapsedRouter} />);

		expect(
			await screen.findByText("stored-collapsed-route"),
		).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "collapsed");

		unmount();
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "true");
		const expandedRouter = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>stored-expanded-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={expandedRouter} />);

		expect(
			await screen.findByText("stored-expanded-route"),
		).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "expanded");
	});

	it("falls back to the viewport default when the stored sidebar preference is invalid", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(true);
		localStorage.setItem(DESKTOP_SIDEBAR_STORAGE_KEY, "maybe");
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>account-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="shell-desktop-sidebar"]'),
		).toHaveAttribute("data-state", "expanded");
	});

	it("keeps the desktop sidebar usable when preference storage is unavailable", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });
		mockXlViewport(false);
		const getItemSpy = vi
			.spyOn(Storage.prototype, "getItem")
			.mockImplementation((key: string) => {
				if (key === DESKTOP_SIDEBAR_STORAGE_KEY) {
					throw new Error("storage unavailable");
				}
				return null;
			});
		const setItemSpy = vi
			.spyOn(Storage.prototype, "setItem")
			.mockImplementation((key: string) => {
				if (key === DESKTOP_SIDEBAR_STORAGE_KEY) {
					throw new Error("storage unavailable");
				}
			});
		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{ path: "/app/account", element: <div>account-route</div> },
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const sidebar = document.querySelector(
			'[data-slot="shell-desktop-sidebar"]',
		);
		expect(sidebar).toHaveAttribute("data-state", "collapsed");

		fireEvent.click(screen.getByRole("button", { name: "Expand navigation" }));

		expect(sidebar).toHaveAttribute("data-state", "expanded");
		expect(setItemSpy).toHaveBeenCalledWith(
			DESKTOP_SIDEBAR_STORAGE_KEY,
			"true",
		);

		getItemSpy.mockRestore();
		setItemSpy.mockRestore();
	});

	it("hides the account mobile topbar brand and removes the desktop search box", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		const topbar = screen.getByRole("banner");
		expect(
			within(topbar).queryByRole("link", { name: /AsterYggdrasil/ }),
		).not.toBeInTheDocument();
		expect(
			within(topbar).queryByPlaceholderText(
				"Search players, UUIDs, sessions, or settings...",
			),
		).not.toBeInTheDocument();
		expect(within(topbar).queryByText("⌘K")).not.toBeInTheDocument();
	});

	it("keeps the admin mobile topbar brand while removing the desktop search box", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/admin/settings",
							element: <div>admin-settings-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/admin/settings"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("admin-settings-route")).toBeInTheDocument();
		const topbar = screen.getByRole("banner");
		const adminLink = within(topbar).getByRole("link", {
			name: "Administration",
		});
		expect(adminLink).toHaveAttribute("href", "/app/admin");
		expect(adminLink).toHaveTextContent("Administration");
		expect(adminLink.querySelector("img")).toBeNull();
		expect(
			within(topbar).queryByPlaceholderText(
				"Search players, UUIDs, sessions, or settings...",
			),
		).not.toBeInTheDocument();
		expect(within(topbar).queryByText("⌘K")).not.toBeInTheDocument();
	});

	it("opens the shared app navigation from the mobile topbar", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Open navigation" }));

		const drawer = document.querySelector('[data-slot="shell-mobile-drawer"]');
		expect(drawer).toBeTruthy();
		expect(drawer).toHaveClass("translate-x-0", "shadow-2xl");
		expect(within(drawer as HTMLElement).getByText("Workspace")).toBeVisible();
		fireEvent.click(
			within(drawer as HTMLElement).getByRole("button", { name: "Admin" }),
		);
		expect(
			within(drawer as HTMLElement).getByRole("link", { name: "Users" }),
		).toHaveAttribute("href", "/app/admin/users");
		expect(screen.getByText("account-route")).toBeInTheDocument();

		fireEvent.click(
			within(drawer as HTMLElement).getByRole("button", { name: "Close" }),
		);

		expect(drawer).toHaveClass("-translate-x-[calc(100%+1rem)]", "shadow-none");
	});

	it("shows home and personal settings actions in the admin user menu", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/admin/settings",
							element: <div>admin-settings-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/admin/settings"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("admin-settings-route")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "alex" }));

		const menu = document.querySelector('[data-slot="dropdown-menu-content"]');
		expect(menu).toBeTruthy();
		expect(
			within(menu as HTMLElement).getByRole("menuitem", {
				name: "Back to home",
			}),
		).toHaveAttribute("href", "/");
		expect(
			within(menu as HTMLElement).getByRole("menuitem", {
				name: "Account & security",
			}),
		).toHaveAttribute("href", "/app/account/settings");
		expect(
			within(menu as HTMLElement).queryByRole("menuitem", {
				name: "Admin",
			}),
		).not.toBeInTheDocument();
		expect(
			within(menu as HTMLElement).queryByRole("separator"),
		).not.toBeInTheDocument();
	});

	it("shows a home action in the account user menu", async () => {
		setAuthenticatedUser(undefined, { isAdmin: true });

		const router = createMemoryRouter(
			[
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "alex" }));

		const menu = document.querySelector('[data-slot="dropdown-menu-content"]');
		expect(menu).toBeTruthy();
		expect(
			within(menu as HTMLElement).getByRole("menuitem", {
				name: "Back to home",
			}),
		).toHaveAttribute("href", "/");
		expect(
			within(menu as HTMLElement).getByRole("menuitem", {
				name: "Account & security",
			}),
		).toHaveAttribute("href", "/app/account/settings");
	});

	it("shows a success toast after logging out from the user menu", async () => {
		setAuthenticatedUser();

		const router = createMemoryRouter(
			[
				{
					path: "/",
					element: <div>home-route</div>,
				},
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "alex" }));
		fireEvent.click(screen.getByRole("menuitem", { name: "Logout" }));

		await waitFor(() => {
			expect(authServiceMock.logout).toHaveBeenCalled();
		});
		expect(toastMock.success).toHaveBeenCalledWith("Logged out");
		// Leaving the app is a full navigation: `/` may be a custom landing page.
		await waitFor(() => expect(goToLandingPageMock).toHaveBeenCalledTimes(1));
		expect(goToLandingPageMock).toHaveBeenCalledWith("/");
	});

	it("warns but still leaves the shell when logout revocation fails", async () => {
		setAuthenticatedUser();
		authServiceMock.logout.mockRejectedValueOnce(new Error("network gone"));

		const router = createMemoryRouter(
			[
				{
					path: "/app/login",
					element: <div>login-route</div>,
				},
				{
					element: <AppLayout />,
					children: [
						{
							path: "/app/account",
							element: <div>account-route</div>,
						},
					],
				},
			],
			{ initialEntries: ["/app/account"] },
		);

		render(<RouterProvider router={router} />);

		expect(await screen.findByText("account-route")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "alex" }));
		fireEvent.click(screen.getByRole("menuitem", { name: "Logout" }));

		await waitFor(() => {
			expect(toastMock.warning).toHaveBeenCalledWith(
				"Signed out, but we could not confirm the server ended this session. Refresh to retry.",
			);
		});
		expect(toastMock.success).not.toHaveBeenCalled();
		// Stay inside the app (a full navigation would drop the warning toast)
		// but leave the protected area.
		expect(await screen.findByText("login-route")).toBeInTheDocument();
		expect(router.state.location.pathname).toBe("/app/login");
		expect(goToLandingPageMock).not.toHaveBeenCalled();
	});
});
