import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import MinecraftProfilesPage from "@/pages/account/MinecraftProfilesPage";
import {
	baseProfiles,
	cursorPage,
	openDeleteProfileDialog,
	openRenameDialog,
	openTextureManager,
	profile,
	queryTableRowFor,
	renderPage,
	rowFor,
	texture,
	topDialog,
	uploadedTexture,
} from "@/pages/account/minecraft-profiles-page/testSupport";
import { useAuthStore } from "@/stores/authStore";
import { profileTextureStore } from "@/stores/profileTextureStore";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const loggerMock = vi.hoisted(() => ({
	warn: vi.fn(),
	error: vi.fn(),
	debug: vi.fn(),
}));

const yggdrasilServiceMock = vi.hoisted(() => ({
	bindProfileTexture: vi.fn(),
	createProfile: vi.fn(),
	deleteProfile: vi.fn(),
	listProfileTextures: vi.fn(),
	listProfiles: vi.fn(),
	listWardrobeTextures: vi.fn(),
	renameProfile: vi.fn(),
	unbindProfileTexture: vi.fn(),
	uploadWardrobeTexture: vi.fn(),
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => {
			const suffix =
				values && Object.keys(values).length > 0
					? ` ${JSON.stringify(values)}`
					: "";
			return `${key}${suffix}`;
		},
	}),
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

vi.mock("@/lib/logger", () => ({
	logger: loggerMock,
}));

vi.mock("@/services/yggdrasilService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/yggdrasilService")>();
	return {
		...actual,
		yggdrasilService: yggdrasilServiceMock,
	};
});

vi.mock("@/components/ui/tooltip", () => ({
	Tooltip: ({ children }: { children: React.ReactNode }) => (
		<div data-testid="tooltip">{children}</div>
	),
	TooltipContent: ({ children }: { children: React.ReactNode }) => (
		<span role="tooltip">{children}</span>
	),
	TooltipProvider: ({ children }: { children: React.ReactNode }) => (
		<>{children}</>
	),
	TooltipTrigger: ({
		children,
		render,
	}: {
		children: React.ReactNode;
		render: React.ReactElement;
	}) => render ?? <>{children}</>,
}));

vi.mock("@/components/yggdrasil/MinecraftPreview", () => ({
	MinecraftPreview: ({
		label,
		playerName,
	}: {
		label: string;
		playerName?: string | null;
	}) => (
		<div data-testid="minecraft-preview">
			<span>{label}</span>
			<span>{playerName}</span>
		</div>
	),
}));

const originalRefreshQuotas = useAuthStore.getState().refreshQuotas;

function quotaUser(quotas: Record<string, unknown>) {
	return {
		id: 7,
		username: "alex",
		email: "alex@example.com",
		email_change_pending: false,
		email_standing: "proven",
		must_change_password: false,
		has_password: true,
		operator_scopes: [],
		profile: {
			display_name: null,
			avatar: {
				source: "none",
				url_512: null,
				url_1024: null,
				version: 0,
			},
		},
		role: "user",
		status: "active",
		quotas,
	};
}

describe("MinecraftProfilesPage", () => {
	afterEach(() => {
		useAuthStore.setState({ user: null, refreshQuotas: originalRefreshQuotas });
	});

	beforeEach(() => {
		vi.clearAllMocks();
		// The profile texture cache is a module-level singleton; without this
		// reset one test's loader results would leak into the next.
		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			cursorPage(baseProfiles),
		);
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue({
			items: [],
			limit: 50,
			next_cursor: null,
			total: 0,
		});
		yggdrasilServiceMock.listProfileTextures.mockResolvedValue([]);
		yggdrasilServiceMock.createProfile.mockResolvedValue(
			profile("created-profile", "CreatedName"),
		);
		yggdrasilServiceMock.renameProfile.mockResolvedValue(
			profile("profile-one", "NewName"),
		);
		yggdrasilServiceMock.deleteProfile.mockResolvedValue(undefined);
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValue(
			uploadedTexture(),
		);
		yggdrasilServiceMock.bindProfileTexture.mockResolvedValue(texture());
		yggdrasilServiceMock.unbindProfileTexture.mockResolvedValue(undefined);
	});

	it("loads the first page with default page size 5 and selects the first profile", async () => {
		await renderPage();

		expect(yggdrasilServiceMock.listProfiles).toHaveBeenCalledWith(
			{ after_id: undefined, limit: 5 },
			expect.any(AbortSignal),
		);
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfileTextures).toHaveBeenCalledWith(
				"profile-one",
				expect.any(AbortSignal),
			);
		});
		// The avatar strip resolves the remaining page rows through the same
		// cached texture loader; profile-one is shared with the detail panel.
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfileTextures).toHaveBeenCalledWith(
				"profile-two",
				expect.any(AbortSignal),
			);
		});
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"OldName",
		);
		expect(
			screen.getByText(/admin\.pagination\.entriesPage/),
		).toBeInTheDocument();
		expect(
			screen.getByText('admin.pagination.pageSizeOption {"count":5}'),
		).toBeInTheDocument();
	});

	it("renders identity cards with avatars, short UUID and row actions", async () => {
		yggdrasilServiceMock.listProfileTextures.mockImplementation(
			async (uuid: string) =>
				uuid === "profile-one"
					? [
							{
								source: "bound",
								texture_type: "skin",
								url: "/textures/profile-one-skin.png",
							},
						]
					: [],
		);

		await renderPage();

		expect(
			screen.queryByText("profiles.totalProfiles"),
		).not.toBeInTheDocument();

		const firstRow = rowFor("OldName");
		expect(within(firstRow).getByText("profile-one")).toBeInTheDocument();
		await waitFor(() => {
			const avatarImage = within(firstRow).getByTestId(
				"profile-skin-avatar-image-profile-one",
			);
			expect(avatarImage).toHaveAttribute(
				"src",
				"/textures/profile-one-skin.png",
			);
			expect(avatarImage).toHaveAttribute("draggable", "false");
		});
		fireEvent.click(
			within(firstRow).getByTestId("profile-actions-profile-one"),
		);
		expect(
			await screen.findByTestId("profile-textures-action-profile-one"),
		).toBeVisible();
		expect(
			screen.getByTestId("profile-rename-action-profile-one"),
		).toBeVisible();
		expect(
			screen.getByTestId("profile-card-delete-action-profile-one"),
		).toBeVisible();
		expect(
			screen.getByTestId("profile-delete-action-profile-one"),
		).toBeVisible();
		expect(
			screen.getByRole("button", { name: "profiles.copyUuid" }),
		).toBeInTheDocument();
		expect(screen.getByText("profiles.dangerZoneTitle")).toBeInTheDocument();
		expect(screen.getByText("profiles.dangerZoneDescription")).toHaveClass(
			"text-destructive",
		);

		const secondRow = rowFor("SecondName");
		expect(
			within(secondRow).queryByTestId("profile-skin-avatar-image-profile-two"),
		).not.toBeInTheDocument();
	});

	it("falls back to the profile icon when skin avatar metadata fails to load", async () => {
		// Only the avatar strip's row beyond the selected one fails; the shared
		// cache keeps the detail panel's textures working, and the avatar load
		// degrades to the fallback icon without a toast.
		yggdrasilServiceMock.listProfileTextures.mockImplementation(
			async (uuid: string) => {
				if (uuid === "profile-two") {
					throw new Error("avatar metadata unavailable");
				}
				return [];
			},
		);

		await renderPage();

		await waitFor(() => {
			expect(loggerMock.warn).toHaveBeenCalledWith(
				"Failed to load Minecraft profile skin avatars",
				expect.any(Error),
			);
		});
		expect(rowFor("OldName")).toBeInTheDocument();
		expect(
			within(rowFor("OldName")).queryByTestId(
				"profile-skin-avatar-image-profile-one",
			),
		).not.toBeInTheDocument();
		expect(toastMock.error).not.toHaveBeenCalledWith(
			"avatar metadata unavailable",
		);
	});

	it("searches profiles on the server after debounce and shows the empty state", async () => {
		await renderPage();
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			cursorPage([baseProfiles[1]], 5, 1),
		);

		fireEvent.change(
			screen.getByPlaceholderText("profiles.searchPlaceholder"),
			{
				target: { value: "second" },
			},
		);
		expect(screen.getByTestId("profile-search-spinner")).toBeInTheDocument();
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfiles).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					limit: 5,
					query: "second",
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(queryTableRowFor("OldName")).not.toBeInTheDocument();
			expect(rowFor("SecondName")).toBeInTheDocument();
		});
		expect(screen.getByTestId("profile-search-icon")).toBeInTheDocument();
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"SecondName",
		);

		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			cursorPage([], 5, 0),
		);
		fireEvent.change(
			screen.getByPlaceholderText("profiles.searchPlaceholder"),
			{
				target: { value: "missing" },
			},
		);
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfiles).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					limit: 5,
					query: "missing",
				},
				expect.any(AbortSignal),
			);
		});
		expect(
			await screen.findByText("profiles.noSearchResults"),
		).toBeInTheDocument();
		expect(screen.queryByText("SecondName")).not.toBeInTheDocument();
	});

	it("shows the empty profile state without pagination when the account has no profiles", async () => {
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(cursorPage([]));

		render(
			<MemoryRouter>
				<MinecraftProfilesPage />
			</MemoryRouter>,
		);

		expect(await screen.findByText("profiles.noProfiles")).toBeInTheDocument();
		expect(
			screen.getByText("profiles.noProfilesDescription"),
		).toBeInTheDocument();
		expect(
			screen.queryByText(/admin\.pagination\.entriesPage/),
		).not.toBeInTheDocument();
		expect(yggdrasilServiceMock.listProfileTextures).not.toHaveBeenCalled();
	});

	it("creates a profile, reloads the first page, and selects the created profile", async () => {
		await renderPage();
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			cursorPage(
				[profile("created-profile", "CreatedName"), ...baseProfiles],
				5,
				3,
			),
		);

		fireEvent.change(screen.getByLabelText("profiles.profileName"), {
			target: { value: "CreatedName" },
		});
		fireEvent.click(screen.getByRole("button", { name: /common.create/ }));

		await waitFor(() => {
			expect(yggdrasilServiceMock.createProfile).toHaveBeenCalledWith({
				name: "CreatedName",
			});
		});
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfiles).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					limit: 5,
				},
				expect.any(AbortSignal),
			);
		});
		expect(screen.getByLabelText("profiles.profileName")).toHaveValue("");
		await waitFor(() =>
			expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
				"CreatedName",
			),
		);
	});

	it("surfaces create errors and keeps the typed profile name", async () => {
		yggdrasilServiceMock.createProfile.mockRejectedValueOnce(
			new Error("name already exists"),
		);
		await renderPage();

		fireEvent.change(screen.getByLabelText("profiles.profileName"), {
			target: { value: "TakenName" },
		});
		fireEvent.click(screen.getByRole("button", { name: /common.create/ }));

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("name already exists");
		});
		expect(screen.getByLabelText("profiles.profileName")).toHaveValue(
			"TakenName",
		);
	});

	it("opens texture management from the selected table row without exposing it as a standalone panel", async () => {
		yggdrasilServiceMock.listProfileTextures.mockResolvedValueOnce([
			texture({ texture_type: "skin" }),
			texture({
				hash: "cape-hash",
				id: 8,
				texture_model: "default",
				texture_type: "cape",
			}),
		]);
		await renderPage();

		const dialog = await openTextureManager("profile-one");

		expect(
			within(dialog).getByText("profiles.textureTitle"),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText(
				'profiles.textureManageDialogDescription {"name":"OldName"}',
			),
		).toBeInTheDocument();
		expect(screen.getAllByText("profiles.textureTitle")).toHaveLength(1);
		expect(
			within(dialog).getAllByText("wardrobe.type.skin").length,
		).toBeGreaterThan(0);
		expect(
			within(dialog).getAllByText("wardrobe.type.cape").length,
		).toBeGreaterThan(0);
	});

	it("treats default fallback textures as unbound in the texture manager", async () => {
		yggdrasilServiceMock.listProfileTextures.mockResolvedValueOnce([
			texture({
				id: 0,
				hash: "default-skin-hash",
				source: "default",
				texture_type: "skin",
			}),
		]);
		await renderPage();

		const manager = await openTextureManager("profile-one");

		expect(
			within(manager).getByText(
				'profiles.textureSlotDefault {"type":"wardrobe.type.skin"}',
			),
		).toBeInTheDocument();
		expect(
			within(manager).queryByText(
				'profiles.textureSlotReady {"type":"wardrobe.type.skin"}',
			),
		).not.toBeInTheDocument();
		expect(
			within(manager).getAllByRole("button", {
				hidden: true,
				name: /profiles.unbindTextureAction/,
			})[0],
		).toBeDisabled();
		expect(
			within(manager).getAllByRole("button", {
				hidden: true,
				name: /profiles.uploadToWardrobeAction/,
			})[0],
		).toBeEnabled();
	});

	it("renames a profile from the row action, trims whitespace, and reloads the list", async () => {
		await renderPage();
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			cursorPage([
				profile("profile-one", "NewName"),
				profile("profile-two", "SecondName"),
			]),
		);
		const dialog = await openRenameDialog("profile-one");

		const input = within(dialog).getByLabelText("profiles.profileName");
		expect(input).toHaveValue("OldName");
		fireEvent.change(input, { target: { value: " NewName " } });
		fireEvent.click(
			within(dialog).getByRole("button", { name: /common.save/ }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.renameProfile).toHaveBeenCalledWith(
				"profile-one",
				{ name: "NewName" },
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith("profiles.renameToast");
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"NewName",
		);
	});

	it("keeps rename dialog open on API errors and disables blank submissions", async () => {
		yggdrasilServiceMock.renameProfile.mockRejectedValueOnce(
			new Error("invalid profile name"),
		);
		await renderPage();
		let dialog = await openRenameDialog("profile-one");

		fireEvent.change(within(dialog).getByLabelText("profiles.profileName"), {
			target: { value: "   " },
		});
		expect(
			within(dialog).getByRole("button", { name: /common.save/ }),
		).toBeDisabled();
		fireEvent.change(within(dialog).getByLabelText("profiles.profileName"), {
			target: { value: "BadName" },
		});
		fireEvent.click(
			within(dialog).getByRole("button", { name: /common.save/ }),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("invalid profile name");
		});
		dialog = screen.getByRole("dialog");
		expect(within(dialog).getByLabelText("profiles.profileName")).toHaveValue(
			"BadName",
		);
	});

	it("deletes the selected profile from a row action and reloads from the first page", async () => {
		await renderPage();
		yggdrasilServiceMock.listProfiles.mockResolvedValueOnce(
			cursorPage([profile("profile-two", "SecondName")], 5, 1),
		);
		const dialog = openDeleteProfileDialog("profile-one");

		expect(
			within(dialog).getByText(
				'profiles.deleteProfileDescription {"name":"OldName"}',
			),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText("profiles.deleteProfileImpact"),
		).toHaveClass("text-destructive");
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: /profiles.deleteProfileAction/,
			}),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.deleteProfile).toHaveBeenCalledWith(
				"profile-one",
			);
		});
		expect(yggdrasilServiceMock.listProfiles).toHaveBeenLastCalledWith(
			{ after_id: undefined, limit: 5 },
			expect.any(AbortSignal),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"profiles.deleteProfileToast",
		);
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"SecondName",
		);
	});

	it("keeps the delete dialog open and shows an error when profile deletion fails", async () => {
		yggdrasilServiceMock.deleteProfile.mockRejectedValueOnce(
			new Error("profile is locked"),
		);
		await renderPage();
		const dialog = openDeleteProfileDialog("profile-one");

		fireEvent.click(
			within(dialog).getByRole("button", {
				name: /profiles.deleteProfileAction/,
			}),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("profile is locked");
		});
		expect(screen.getByRole("dialog")).toBeInTheDocument();
	});

	it("shows texture load errors without breaking the profile list", async () => {
		yggdrasilServiceMock.listProfileTextures.mockRejectedValueOnce(
			new Error("texture metadata unavailable"),
		);

		await renderPage();

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				"texture metadata unavailable",
			);
		});
		expect(rowFor("OldName")).toBeInTheDocument();
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"OldName",
		);
	});

	it("starts profile deletion from the identity card more menu", async () => {
		await renderPage();
		fireEvent.click(screen.getByTestId("profile-actions-profile-two"));
		fireEvent.click(
			await screen.findByTestId("profile-card-delete-action-profile-two"),
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText(
				'profiles.deleteProfileDescription {"name":"SecondName"}',
			),
		).toBeInTheDocument();
	});

	it("opens the same actions from the identity card right-click menu", async () => {
		await renderPage();
		fireEvent.contextMenu(screen.getByTestId("profile-card-profile-two"), {
			clientX: 24,
			clientY: 24,
		});
		fireEvent.click(
			await screen.findByTestId("profile-card-delete-action-profile-two"),
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText(
				'profiles.deleteProfileDescription {"name":"SecondName"}',
			),
		).toBeInTheDocument();
	});

	it("shows the profile quota hint and blocks creation when the limit is reached", async () => {
		useAuthStore.setState({
			user: quotaUser({
				max_profiles: 1,
				max_textures: 0,
				used_profiles: 1,
				used_textures: 0,
				remaining_profiles: 0,
				remaining_textures: null,
			}),
		});
		await renderPage();

		expect(
			screen.getByText('profiles.quotaReached {"used":1,"max":1}'),
		).toBeInTheDocument();
		const input = screen.getByLabelText("profiles.profileName");
		fireEvent.change(input, { target: { value: "BlockedName" } });
		expect(
			screen.getByRole("button", { name: /common.create/ }),
		).toBeDisabled();
		fireEvent.submit(input.closest("form") as HTMLFormElement);
		expect(yggdrasilServiceMock.createProfile).not.toHaveBeenCalled();
		expect(toastMock.error).toHaveBeenCalledWith("profiles.quotaReachedToast");
	});

	it("shows remaining quota under the limit and refreshes quotas after creation", async () => {
		const refreshQuotas = vi.fn().mockResolvedValue(undefined);
		useAuthStore.setState({
			user: quotaUser({
				max_profiles: 2,
				max_textures: 0,
				used_profiles: 0,
				used_textures: 0,
				remaining_profiles: 2,
				remaining_textures: null,
			}),
			refreshQuotas,
		});
		await renderPage();

		expect(
			screen.getByText(
				'profiles.quotaRemaining {"used":0,"max":2,"remaining":2}',
			),
		).toBeInTheDocument();
		fireEvent.change(screen.getByLabelText("profiles.profileName"), {
			target: { value: "CreatedName" },
		});
		fireEvent.click(screen.getByRole("button", { name: /common.create/ }));
		await waitFor(() => {
			expect(yggdrasilServiceMock.createProfile).toHaveBeenCalledWith({
				name: "CreatedName",
			});
		});
		await waitFor(() => expect(refreshQuotas).toHaveBeenCalled());
	});
});
