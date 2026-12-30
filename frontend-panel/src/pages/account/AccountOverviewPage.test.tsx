import { render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { useAuthStore } from "@/stores/authStore";
import { profileTextureStore } from "@/stores/profileTextureStore";
import type {
	AccountUserBanInfo,
	AuthUserInfo,
	YggdrasilProfilePage,
} from "@/types/api";
import AccountOverviewPage from "./AccountOverviewPage";
import {
	profile,
	texture,
	uploadedTexture,
} from "./minecraft-profiles-page/testSupport";

const accountServiceMock = vi.hoisted(() => ({
	listBans: vi.fn(),
}));

const yggdrasilServiceMock = vi.hoisted(() => ({
	listProfileTextures: vi.fn(),
	listProfiles: vi.fn(),
	listWardrobeTextures: vi.fn(),
}));

vi.mock("@/services/permissionService", () => ({
	permissionService: {
		list: vi.fn().mockImplementation(async () => {
			const { REGISTRY_PERMISSIONS } = await import("@/test/permissions");
			return { permissions: REGISTRY_PERMISSIONS };
		}),
		localizations: vi.fn().mockImplementation(async (locale: string) => {
			const { permissionLocalizationBundle } = await import(
				"@/test/permissions"
			);
			return permissionLocalizationBundle(locale);
		}),
	},
}));

vi.mock("@/services/accountService", () => ({
	accountService: accountServiceMock,
}));

vi.mock("@/services/yggdrasilService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/yggdrasilService")>();
	return {
		...actual,
		yggdrasilService: yggdrasilServiceMock,
	};
});

vi.mock("@/lib/logger", () => ({
	logger: {
		warn: vi.fn(),
		error: vi.fn(),
		debug: vi.fn(),
	},
}));

vi.mock("@/components/yggdrasil/MinecraftPreviewPanel", () => ({
	MinecraftPreviewPanel: ({
		label,
		playerName,
		variant,
	}: {
		label: string;
		playerName?: string | null;
		variant?: string;
	}) => (
		<div data-testid="overview-preview" data-variant={variant ?? ""}>
			<span>{label}</span>
			<span>{playerName}</span>
		</div>
	),
}));

const baseUser: AuthUserInfo = {
	email: "alex@example.com",
	id: 7,
	profile: {
		avatar: {
			source: "none",
			url_1024: null,
			url_512: null,
			version: 0,
		},
		display_name: null,
	},
	role: "user",
	status: "active",
	username: "alex",
};

const primaryProfile = profile("550e8400e29b41d4a716446655440000", "OldName");

const activeBan: AccountUserBanInfo = {
	created_at: "2026-06-18T00:00:00.000Z",
	effective: true,
	effective_status: "active",
	expires_at: null,
	id: 11,
	reason: "Visible policy reason",
	revoked_at: null,
	scopes: [
		"com.astercosm.yggdrasil.capability.texture.upload",
		"com.astercosm.yggdrasil.capability.yggdrasil.access",
	],
	starts_at: "2026-06-18T00:00:00.000Z",
	status: "active",
	updated_at: "2026-06-18T00:00:00.000Z",
};

function profilePage(items = [primaryProfile]): YggdrasilProfilePage {
	return { items, limit: 3, next_cursor: null, total: items.length };
}

function renderPage(user: AuthUserInfo) {
	useAuthStore.setState({
		user,
		checking: false,
		error: null,
		expiresAt: Date.now() + 60_000,
		isAuthStale: false,
		isAuthenticated: true,
		isAdmin: user.role === "admin",
	});

	return render(
		<MemoryRouter>
			<AccountOverviewPage />
		</MemoryRouter>,
	);
}

describe("AccountOverviewPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listProfiles.mockResolvedValue(profilePage());
		yggdrasilServiceMock.listProfileTextures.mockResolvedValue([
			texture({ source: "bound", texture_type: "skin" }),
			texture({ hash: "cape-hash", id: 8, texture_type: "cape" }),
		]);
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue({
			items: [uploadedTexture({ name: "Summer skin" })],
			limit: 3,
			next_cursor: null,
			total: 1,
		});
		accountServiceMock.listBans.mockResolvedValue({
			items: [],
			limit: 8,
			next_cursor: null,
			total: 0,
		});
	});

	it("uses the display name in the welcome hero when one is set", async () => {
		renderPage({
			...baseUser,
			profile: { ...baseUser.profile, display_name: "Aster" },
		});

		expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent(
			"Welcome back, Aster.",
		);
	});

	it("falls back to the username when the display name is blank", async () => {
		renderPage({
			...baseUser,
			profile: { ...baseUser.profile, display_name: "   " },
		});

		expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent(
			"Welcome back, alex.",
		);
	});

	it("shows only the first identity without UUID details or type copy", async () => {
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			profilePage([
				primaryProfile,
				profile("550e8400e29b41d4a716446655440001", "SecondName"),
			]),
		);
		renderPage(baseUser);

		expect(
			await screen.findByRole("heading", { name: "OldName" }),
		).toBeInTheDocument();
		expect(screen.getByText("My identities")).toBeInTheDocument();
		expect(screen.queryByText(/UUID ·/)).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Copy UUID" }),
		).not.toBeInTheDocument();
		expect(screen.getByText("Minecraft identity")).toBeInTheDocument();
		expect(screen.queryByText("SecondName")).not.toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: /Manage identity/ }),
		).toHaveAttribute("href", "/app/account/profiles");
		await waitFor(() => {
			expect(screen.getByTestId("overview-preview")).toHaveTextContent(
				"OldName",
			);
		});
		expect(screen.getByTestId("overview-preview")).toHaveAttribute(
			"data-variant",
			"showcase",
		);
		expect(yggdrasilServiceMock.listProfiles).toHaveBeenCalledWith(
			{ limit: 1 },
			expect.any(AbortSignal),
		);
	});

	it("offers the three quick starts and the help entry", async () => {
		renderPage(baseUser);
		await screen.findByRole("heading", { name: "OldName" });

		expect(
			screen.getByRole("link", { name: /Create identity/ }),
		).toHaveAttribute("href", "/app/account/profiles");
		expect(screen.getByRole("link", { name: /Upload skin/ })).toHaveAttribute(
			"href",
			"/app/account/wardrobe",
		);
		expect(
			screen.getByRole("link", { name: /Explore library/ }),
		).toHaveAttribute("href", "/textures");
		expect(
			screen.getByRole("link", { name: /Read the quick start/ }),
		).toHaveAttribute("href", "/app/account/help");
	});

	it("shows recent wardrobe looks and an empty state when none exist", async () => {
		const { unmount } = renderPage(baseUser);
		expect(await screen.findByText("Summer skin")).toBeInTheDocument();
		unmount();

		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValueOnce({
			items: [],
			limit: 3,
			next_cursor: null,
			total: 0,
		});
		renderPage(baseUser);
		expect(
			await screen.findByText("No looks in the wardrobe yet"),
		).toBeInTheDocument();
	});

	it("shows the empty identity state when the account has no profiles", async () => {
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(profilePage([]));
		renderPage(baseUser);

		expect(
			await screen.findByText("No Minecraft identity yet"),
		).toBeInTheDocument();
		expect(
			screen.getAllByRole("link", { name: /Create identity/ })[0],
		).toHaveAttribute("href", "/app/account/profiles");
	});

	it("shows active capability bans in the overview hero without admin fields", async () => {
		accountServiceMock.listBans.mockResolvedValue({
			items: [activeBan],
			limit: 8,
			next_cursor: null,
			total: 1,
		});

		renderPage(baseUser);

		const hero = (await screen.findByRole("heading", { level: 1 })).closest(
			"section",
		);
		expect(hero).not.toBeNull();
		const heroScope = hero as HTMLElement;
		expect(
			await within(heroScope).findByText(
				"2 capabilities are currently restricted.",
			),
		).toBeInTheDocument();
		expect(
			await within(heroScope).findByText("Texture upload and wardrobe"),
		).toBeInTheDocument();
		expect(
			within(heroScope).getByText("Visible policy reason"),
		).toBeInTheDocument();
		expect(
			within(heroScope).queryByText("internal note"),
		).not.toBeInTheDocument();
		expect(accountServiceMock.listBans).toHaveBeenCalledWith(
			{
				effective_only: true,
				limit: 8,
			},
			expect.any(AbortSignal),
		);
	});

	it("hides the capability status when no bans are active", async () => {
		renderPage(baseUser);
		await screen.findByRole("heading", { name: "OldName" });

		expect(screen.queryByText("Capability ban status")).not.toBeInTheDocument();
		expect(
			screen.queryByText("2 capabilities are currently restricted."),
		).not.toBeInTheDocument();
	});

	it("keeps the overview usable when ban loading fails", async () => {
		accountServiceMock.listBans.mockRejectedValue(new Error("blocked"));

		renderPage(baseUser);

		expect(
			await screen.findByRole("heading", { name: "OldName" }),
		).toBeInTheDocument();
		expect(screen.queryByText("Capability ban status")).not.toBeInTheDocument();
	});
});
