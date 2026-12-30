import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { useInitStatusStore } from "@/stores/initStatusStore";
import { setAuthenticatedUser } from "@/test/authState";
import { deferred } from "@/test/deferred";
import { createAuthUser } from "@/test/fixtures";
import PublicConnectPage from "./PublicConnectPage";

const authServiceMock = vi.hoisted(() => ({
	me: vi.fn(),
}));

const yggdrasilServiceMock = vi.hoisted(() => ({
	listPublicTextureLibraryTextures: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("@/services/yggdrasilService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/yggdrasilService")>();
	return {
		...actual,
		yggdrasilService: {
			...actual.yggdrasilService,
			listPublicTextureLibraryTextures:
				yggdrasilServiceMock.listPublicTextureLibraryTextures,
		},
	};
});

function renderPublicConnectPage() {
	return render(
		<MemoryRouter>
			<PublicConnectPage />
		</MemoryRouter>,
	);
}

describe("PublicConnectPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		useInitStatusStore.getState().reset();
		authServiceMock.me.mockRejectedValue(new Error("unauthenticated"));
		yggdrasilServiceMock.listPublicTextureLibraryTextures.mockResolvedValue({
			items: [],
			limit: 9,
			next_cursor: null,
			total: 0,
		});
	});

	it("renders the public Yggdrasil entry route from public frontend config", async () => {
		useFrontendConfigStore.setState({
			branding: {
				title: "AsterYggdrasil",
				description: "AsterYggdrasil public config",
				faviconUrl: "",
				wordmarkDarkUrl: "",
				wordmarkLightUrl: "",
			},
			config: {
				version: 1,
				csrf_cookie_name: "ygg-csrf",
				branding: {
					title: "AsterYggdrasil",
					description: "AsterYggdrasil public config",
					favicon_url: "",
					wordmark_dark_url: "",
					wordmark_light_url: "",
					site_urls: ["http://localhost:5173"],
					allow_user_registration: true,
				},
				yggdrasil: {
					server_name: "AsterYggdrasil",
					skin_domains: ["localhost"],
					public_base_urls: ["http://localhost:5173"],
					allow_profile_name_login: true,
					allow_skin_upload: true,
					allow_cape_upload: true,
					max_texture_pixels: 4096 * 4096,
					max_texture_upload_bytes: 4 * 1024 * 1024,
				},
			},
			isLoaded: true,
			yggdrasil: {
				server_name: "AsterYggdrasil",
				skin_domains: ["localhost"],
				public_base_urls: ["http://localhost:5173"],
				allow_profile_name_login: true,
				allow_skin_upload: true,
				allow_cape_upload: true,
				max_texture_pixels: 4096 * 4096,
				max_texture_upload_bytes: 4 * 1024 * 1024,
			},
		});

		renderPublicConnectPage();

		expect(
			await screen.findByRole("heading", {
				level: 1,
				name: /Your identity, your world/,
			}),
		).toBeInTheDocument();
		expect(
			screen.getAllByText("AsterYggdrasil public config").length,
		).toBeGreaterThan(0);
		expect(screen.getByLabelText("Language")).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: "Login / Register" }),
		).toHaveAttribute("href", "/app/login");
		expect(screen.getByRole("link", { name: /^Get started$/ })).toHaveAttribute(
			"href",
			"/app/login",
		);
		expect(screen.getByRole("link", { name: "Learn more" })).toHaveAttribute(
			"href",
			"#about",
		);
		expect(
			screen.getByText("More than just a skin server"),
		).toBeInTheDocument();
		expect(screen.getByText("Your Identity")).toBeInTheDocument();
		const identityCard = screen.getByText("Your Identity").closest("article");
		expect(identityCard).not.toBeNull();
		expect(identityCard?.querySelector("img")?.getAttribute("src")).toMatch(
			/static\/images\/home-value-identity\.webp$/,
		);
		expect(
			within(identityCard as HTMLElement).getByText(
				"Manage the Minecraft player identities that belong to you.",
			),
		).toBeInTheDocument();
		expect(screen.getByText("Your Appearance")).toBeInTheDocument();
		const appearanceCard = screen
			.getByText("Your Appearance")
			.closest("article");
		expect(appearanceCard?.querySelector("img")?.getAttribute("src")).toMatch(
			/static\/images\/home-value-appearance\.webp$/,
		);
		expect(screen.getByText("Your Community")).toBeInTheDocument();
		const communityCard = screen.getByText("Your Community").closest("article");
		expect(communityCard?.querySelector("img")?.getAttribute("src")).toMatch(
			/static\/images\/home-value-community\.webp$/,
		);
		expect(
			screen.getByRole("heading", {
				name: "Your identity, everywhere you play",
			}),
		).toBeInTheDocument();
		expect(
			screen.getByRole("heading", { name: "Explore the Community" }),
		).toBeInTheDocument();
	});

	it("renders the public entry through the shared public shell", async () => {
		renderPublicConnectPage();

		expect(
			await screen.findByRole("heading", {
				level: 1,
				name: /Your identity, your world/,
			}),
		).toBeInTheDocument();

		const brandLink = within(screen.getByRole("banner")).getByRole("link", {
			name: /AsterYggdrasil/,
		});
		expect(brandLink).toHaveAttribute("href", "/");
		expect(brandLink.querySelector("img")).toHaveClass("size-10");

		expect(
			document.querySelector('[data-theme-surface="public-shell"]'),
		).toHaveClass("app-shell", "bg-background");
		expect(
			document.querySelector('[data-slot="public-entry-backdrop-image"]'),
		).toBeNull();
		expect(screen.getByLabelText("Language")).toHaveClass("size-10");
		expect(document.querySelector(".public-home-enter")).toBeInTheDocument();
		expect(
			document.querySelector(".app-route-transition"),
		).not.toBeInTheDocument();
	});

	it("shows console CTA on the public entry when authenticated", async () => {
		const user = createAuthUser();
		setAuthenticatedUser(user);
		authServiceMock.me.mockResolvedValue(user);

		renderPublicConnectPage();

		expect(
			await screen.findByRole("link", { name: /Open personal space/ }),
		).toHaveAttribute("href", "/app/account");
		expect(
			screen.getByRole("link", { name: "Learn more" }),
		).toBeInTheDocument();
		expect(screen.queryByText("Get started")).not.toBeInTheDocument();
	});

	it("renders the public entry before the session check finishes, then switches to the authenticated CTA", async () => {
		const user = createAuthUser();
		const me = deferred<typeof user>();
		authServiceMock.me.mockImplementation(() => me.promise);
		useAuthStore.setState({
			user: null,
			checking: true,
			error: null,
			expiresAt: null,
			isAuthStale: false,
			isAuthenticated: false,
			isAdmin: false,
		});

		renderPublicConnectPage();

		expect(
			await screen.findByRole("heading", {
				level: 1,
				name: /Your identity, your world/,
			}),
		).toBeInTheDocument();
		expect(screen.getByRole("link", { name: /^Get started$/ })).toHaveAttribute(
			"href",
			"/app/login",
		);
		expect(
			screen.queryByRole("link", { name: /Open personal space/ }),
		).not.toBeInTheDocument();

		// Session recovery is owned by the app-level bootstrap; drive it here
		// to emulate the boot probe resolving after the public entry rendered.
		void useAuthStore.getState().bootstrap();
		me.resolve(user);

		expect(
			await screen.findByRole("link", { name: /Open personal space/ }),
		).toHaveAttribute("href", "/app/account");
		expect(screen.queryByText("Get started")).not.toBeInTheDocument();
	});
});
