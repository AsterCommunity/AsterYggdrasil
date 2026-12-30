import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import type { MinecraftTextureMetadata } from "@/types/api";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => (values ? `${key} ${JSON.stringify(values)}` : key),
	}),
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-icon={name} />,
}));

vi.mock("@/components/yggdrasil/MinecraftTextureImagePreview", () => ({
	MinecraftTextureImagePreview: ({ textureUrl }: { textureUrl: string }) => (
		<span data-testid="texture-preview" data-url={textureUrl} />
	),
}));

vi.mock("@/pages/account/texture-wardrobe-page/WardrobeUploadDialog", () => ({
	WardrobeUploadDialog: () => <div data-testid="wardrobe-upload-dialog" />,
}));

import {
	ProfileDeleteDialog,
	ProfileRenameDialog,
	ProfileTextureDialogs,
} from "./profileDialogs";

function wardrobeTexture(
	overrides: Partial<MinecraftTextureMetadata> = {},
): MinecraftTextureMetadata {
	return {
		display_name: null,
		id: 1,
		name: "Skin one",
		preview_url: "/preview/1.png",
		source: "bound",
		texture_id: 1,
		texture_type: "skin",
		url: "/texture/1.png",
		...overrides,
	} as MinecraftTextureMetadata;
}

function controller(
	overrides: Record<string, unknown> = {},
): MinecraftProfilesPageController {
	const state = {
		deleteDialogOpen: false,
		deleteProfileDialogOpen: false,
		dragActive: false,
		file: null,
		textureDialogOpen: false,
		textureManageDialogOpen: true,
		textureType: "skin",
		uploadName: "",
		uploadTextureType: "skin",
		...((overrides.state as Record<string, unknown>) ?? {}),
	};
	return {
		activeTexture: wardrobeTexture(),
		bindingTextureId: null,
		deletingProfile: false,
		dispatch: vi.fn(),
		loading: false,
		model: "classic",
		onBindWardrobeTexture: vi.fn(),
		onDeleteProfile: vi.fn(),
		onDeleteTexture: vi.fn(),
		onDragTextureFile: vi.fn(),
		onDropTextureFile: vi.fn(),
		onLeaveTextureDropZone: vi.fn(),
		onOpenDeleteTextureDialog: vi.fn(),
		onOpenTextureDialog: vi.fn(),
		onRenameProfile: vi.fn((event: { preventDefault: () => void }) => {
			event.preventDefault();
		}),
		onSelectTextureFile: vi.fn(),
		onUploadTexture: vi.fn(),
		renameDialogOpen: true,
		renameName: "Alex",
		renaming: false,
		selectedProfile: { id: "p1", name: "Alex" },
		selectedUuid: "uuid-1",
		state,
		texturesLoading: false,
		wardrobeLoading: false,
		wardrobeTextures: [
			wardrobeTexture({ id: 1 }),
			wardrobeTexture({ id: 2, name: "Skin two", source: "library" }),
		],
		...overrides,
	} as unknown as MinecraftProfilesPageController;
}

function renderWithRouter(element: React.ReactNode) {
	return render(<MemoryRouter>{element}</MemoryRouter>);
}

describe("ProfileTextureDialogs", () => {
	it("renders slots, wardrobe textures, and invokes texture actions", () => {
		const props = controller();
		renderWithRouter(<ProfileTextureDialogs controller={props} />);

		expect(
			screen.getByRole("heading", {
				name: "profiles.textureTitle",
			}),
		).toBeInTheDocument();
		expect(
			screen.getByText(
				/profiles\.textureManageDialogDescription \{"name":"Alex"\}/,
			),
		).toBeInTheDocument();
		expect(
			screen.getByText(
				/profiles\.textureSlotReady \{"type":"wardrobe\.type\.skin"\}/,
			),
		).toBeInTheDocument();
		expect(screen.getAllByTestId("texture-preview")[0]).toHaveAttribute(
			"data-url",
			"/texture/1.png",
		);

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.type.cape" }));
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "textureType",
			value: "cape",
		});

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.uploadToWardrobeAction" }),
		);
		expect(props.onOpenTextureDialog).toHaveBeenCalledWith("skin");

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.unbindTextureAction" }),
		);
		expect(props.onOpenDeleteTextureDialog).toHaveBeenCalledWith("skin");

		const bound = screen.getByRole("button", {
			name: /profiles\.bindTextureActionFor \{"name":"Skin one"\}/,
		});
		const other = screen.getByRole("button", {
			name: /profiles\.bindTextureActionFor \{"name":"Skin two"\}/,
		});
		expect(bound).toBeDisabled();
		expect(bound).toHaveAttribute("aria-pressed", "true");
		expect(
			screen.getByText("profiles.textureBoundCurrent"),
		).toBeInTheDocument();
		fireEvent.click(other);
		expect(props.onBindWardrobeTexture).toHaveBeenCalledWith("skin", 2);

		fireEvent.click(
			screen.getByRole("link", { name: "profiles.wardrobeManageLink" }),
		);
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "textureManageDialogOpen",
			value: false,
		});

		fireEvent.click(screen.getAllByRole("button", { name: "common.close" })[0]);
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "textureManageDialogOpen",
			value: false,
		});
	});

	it("shows loading, empty wardrobe, default texture, and pending bind states", () => {
		const { unmount } = renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({
					texturesLoading: true,
					wardrobeLoading: true,
				})}
			/>,
		);
		expect(
			screen.getByText("profiles.textureMetadataLoading"),
		).toBeInTheDocument();
		expect(screen.getByText("profiles.wardrobeLoading")).toBeInTheDocument();
		unmount();

		const { unmount: unmountEmpty } = renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({ wardrobeTextures: [] })}
			/>,
		);
		expect(
			screen.getByText(
				/profiles\.wardrobeEmptyForType \{"type":"wardrobe\.type\.skin"\}/,
			),
		).toBeInTheDocument();
		unmountEmpty();

		const { unmount: unmountDefault } = renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({
					activeTexture: wardrobeTexture({ source: "default" }),
				})}
			/>,
		);
		expect(
			screen.getByText(
				/profiles\.textureSlotDefault \{"type":"wardrobe\.type\.skin"\}/,
			),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "profiles.unbindTextureAction" }),
		).toBeDisabled();
		unmountDefault();

		renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({
					activeTexture: null,
					bindingTextureId: 2,
					selectedProfile: null,
				})}
			/>,
		);
		expect(
			screen.getByText(
				/profiles\.textureSlotEmpty \{"type":"wardrobe\.type\.skin"\}/,
			),
		).toBeInTheDocument();
		expect(
			screen.getAllByText("profiles.workbenchEmptyHint").length,
		).toBeGreaterThan(0);
		expect(
			screen.getByRole("button", { name: "profiles.uploadToWardrobeAction" }),
		).toBeDisabled();
		const pending = screen.getByRole("button", {
			name: /profiles\.bindTextureActionFor \{"name":"Skin two"\}/,
		});
		expect(pending).toBeDisabled();
		expect(pending.querySelector('[data-icon="Spinner"]')).toBeInTheDocument();
	});

	it("renders the delete texture dialog summary and actions", () => {
		const props = controller({
			activeTexture: wardrobeTexture({
				display_name: "  Seasonal skin  ",
				texture_type: "cape",
			}),
			state: { deleteDialogOpen: true, textureManageDialogOpen: false },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);

		expect(screen.getByText(/profiles\.deleteDialogTitle/)).toBeInTheDocument();
		expect(
			screen.getByText(/profiles\.deleteDialogDescription/),
		).toBeInTheDocument();
		expect(screen.getByText("Seasonal skin")).toBeInTheDocument();
		expect(screen.getAllByText("wardrobe.type.cape").length).toBeGreaterThan(0);

		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "deleteDialogOpen",
			value: false,
		});

		fireEvent.click(
			screen.getAllByRole("button", {
				name: "profiles.unbindTextureAction",
			})[0],
		);
		expect(props.onDeleteTexture).toHaveBeenCalled();
	});

	it("shows fallback names, loading, and disabled delete buttons", () => {
		const { unmount } = renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({
					activeTexture: wardrobeTexture({
						display_name: " ",
						name: "Raw name",
					}),
					loading: true,
					selectedProfile: null,
					selectedUuid: null,
					state: { deleteDialogOpen: true, textureManageDialogOpen: false },
				})}
			/>,
		);
		expect(screen.getByText("Raw name")).toBeInTheDocument();
		expect(
			screen.getAllByText("profiles.workbenchEmptyHint").length,
		).toBeGreaterThan(0);
		const deleteButton = screen.getByRole("button", {
			name: "profiles.unbindTextureAction",
		});
		expect(deleteButton).toBeDisabled();
		expect(
			deleteButton.querySelector('[data-icon="Spinner"]'),
		).toBeInTheDocument();
		unmount();

		renderWithRouter(
			<ProfileTextureDialogs
				controller={controller({
					activeTexture: null,
					selectedProfile: null,
					state: { deleteDialogOpen: true, textureManageDialogOpen: false },
				})}
			/>,
		);
		expect(
			screen.getAllByText("profiles.workbenchEmptyHint").length,
		).toBeGreaterThan(0);
		expect(
			screen.getByRole("button", { name: "profiles.unbindTextureAction" }),
		).toBeDisabled();
	});
});

describe("ProfileRenameDialog", () => {
	it("dispatches input changes, submits, and cancels when idle", () => {
		const props = controller();
		renderWithRouter(<ProfileRenameDialog controller={props} />);

		const input = screen.getByLabelText("profiles.profileName");
		expect(input).toHaveValue("Alex");
		fireEvent.change(input, { target: { value: "Steve" } });
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "renameName",
			value: "Steve",
		});

		fireEvent.submit(input.closest("form") as HTMLFormElement);
		expect(props.onRenameProfile).toHaveBeenCalledTimes(1);

		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "renameDialogOpen",
			value: false,
		});
	});

	it("disables save for blank names and shows saving state", () => {
		const { unmount } = renderWithRouter(
			<ProfileRenameDialog controller={controller({ renameName: "   " })} />,
		);
		expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
		unmount();

		renderWithRouter(
			<ProfileRenameDialog
				controller={controller({ renameName: "Alex", renaming: true })}
			/>,
		);
		expect(
			screen.getByRole("button", { name: "common.cancel" }),
		).toBeDisabled();
		expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
		expect(document.querySelector('[data-icon="Spinner"]')).toBeInTheDocument();
	});
});

describe("ProfileDeleteDialog", () => {
	it("shows the profile impact and deletes on confirmation", () => {
		const props = controller({
			state: { deleteProfileDialogOpen: true },
		});
		renderWithRouter(<ProfileDeleteDialog controller={props} />);

		expect(
			screen.getByText(/profiles\.deleteProfileDescription \{"name":"Alex"\}/),
		).toBeInTheDocument();
		expect(
			screen.getByText("profiles.deleteProfileImpact"),
		).toBeInTheDocument();

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.deleteProfileAction" }),
		);
		expect(props.onDeleteProfile).toHaveBeenCalledTimes(1);

		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "deleteProfileDialogOpen",
			value: false,
		});
	});

	it("disables deletion without a profile or while deleting", () => {
		const { unmount } = renderWithRouter(
			<ProfileDeleteDialog
				controller={controller({
					selectedProfile: null,
					state: { deleteProfileDialogOpen: true },
				})}
			/>,
		);
		expect(
			screen.getAllByText("profiles.workbenchEmptyHint").length,
		).toBeGreaterThan(0);
		expect(screen.queryByText("profiles.deleteProfileImpact")).toBeNull();
		expect(
			screen.getByRole("button", { name: "profiles.deleteProfileAction" }),
		).toBeDisabled();
		unmount();

		renderWithRouter(
			<ProfileDeleteDialog
				controller={controller({
					deletingProfile: true,
					state: { deleteProfileDialogOpen: true },
				})}
			/>,
		);
		expect(
			screen.getByRole("button", { name: "common.cancel" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "profiles.deleteProfileAction" }),
		).toBeDisabled();
		expect(document.querySelector('[data-icon="Spinner"]')).toBeInTheDocument();
	});
});
