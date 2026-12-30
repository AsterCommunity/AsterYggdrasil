import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import type { MinecraftTextureMetadata } from "@/types/api";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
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
		textureManageDialogOpen: false,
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
		model: "default",
		onBindWardrobeTexture: vi.fn(),
		onDeleteProfile: vi.fn(),
		onDeleteTexture: vi.fn(),
		onDragTextureFile: vi.fn(),
		onDropTextureFile: vi.fn(),
		onLeaveTextureDropZone: vi.fn(),
		onOpenDeleteTextureDialog: vi.fn(),
		onOpenTextureDialog: vi.fn(),
		onRenameProfile: vi.fn(),
		onSelectTextureFile: vi.fn(),
		onUploadTexture: vi.fn(),
		renameDialogOpen: false,
		renameName: "Alex",
		renaming: false,
		selectedProfile: { id: "p1", name: "Alex" },
		selectedUuid: "uuid-1",
		state,
		texturesLoading: false,
		wardrobeLoading: false,
		wardrobeTextures: [wardrobeTexture()],
		...overrides,
	} as unknown as MinecraftProfilesPageController;
}

function renderWithRouter(element: React.ReactNode) {
	return render(<MemoryRouter>{element}</MemoryRouter>);
}

describe("profile dialogs open-change dispatch", () => {
	it("dispatches manage dialog close on Escape", async () => {
		const props = controller({
			state: { textureManageDialogOpen: true },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);

		expect(
			screen.getByRole("dialog", { name: "profiles.textureTitle" }),
		).toBeInTheDocument();
		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(props.dispatch).toHaveBeenCalledWith({
				type: "textureManageDialogOpen",
				value: false,
			});
		});
	});

	it("dispatches delete texture dialog close on Escape", async () => {
		const props = controller({
			state: { deleteDialogOpen: true },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);

		expect(
			screen.getByRole("dialog", { name: /profiles\.deleteDialogTitle/ }),
		).toBeInTheDocument();
		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(props.dispatch).toHaveBeenCalledWith({
				type: "deleteDialogOpen",
				value: false,
			});
		});
	});

	it("dispatches rename dialog close on Escape", async () => {
		const props = controller({ renameDialogOpen: true });
		renderWithRouter(<ProfileRenameDialog controller={props} />);

		expect(
			screen.getByRole("dialog", { name: "profiles.renameTitle" }),
		).toBeInTheDocument();
		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(props.dispatch).toHaveBeenCalledWith({
				type: "renameDialogOpen",
				value: false,
			});
		});
	});

	it("dispatches delete profile dialog close on Escape", async () => {
		const props = controller({
			state: { deleteProfileDialogOpen: true },
		});
		renderWithRouter(<ProfileDeleteDialog controller={props} />);

		expect(
			screen.getByRole("dialog", { name: "profiles.deleteProfileTitle" }),
		).toBeInTheDocument();
		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(props.dispatch).toHaveBeenCalledWith({
				type: "deleteProfileDialogOpen",
				value: false,
			});
		});
	});
});

describe("ProfileTextureDialogs upload dialog", () => {
	it("forwards cancel, name, and texture type changes", async () => {
		const props = controller({
			state: { textureDialogOpen: true },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);

		const dialog = await screen.findByRole("dialog", {
			name: "wardrobe.uploadTitle",
		});

		const nameInput = within(dialog).getByLabelText("wardrobe.textureName");
		fireEvent.change(nameInput, { target: { value: "My Cape" } });
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "uploadName",
			value: "My Cape",
		});

		fireEvent.click(
			within(dialog).getByRole("radio", { name: "home.textureTypeCape" }),
		);
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "textureType",
			value: "cape",
		});
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "uploadTextureType",
			value: "cape",
		});
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "file",
			value: null,
		});
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "dragActive",
			value: false,
		});

		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.cancel" }),
		);
		expect(props.dispatch).toHaveBeenCalledWith({
			type: "textureDialogOpen",
			value: false,
		});
	});

	it("dispatches upload dialog open-change on Escape", async () => {
		const props = controller({
			state: { textureDialogOpen: true },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);
		await screen.findByRole("dialog", { name: "wardrobe.uploadTitle" });

		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(props.dispatch).toHaveBeenCalledWith({
				type: "textureDialogOpen",
				value: false,
			});
		});
	});

	it("forwards upload dialog file and drag callbacks", async () => {
		const props = controller({
			state: { textureDialogOpen: true },
		});
		renderWithRouter(<ProfileTextureDialogs controller={props} />);
		const dialog = await screen.findByRole("dialog", {
			name: "wardrobe.uploadTitle",
		});

		const fileInput = within(dialog).getByLabelText("profiles.file");
		const file = new File(["pixels"], "skin.png", { type: "image/png" });
		fireEvent.change(fileInput, { target: { files: [file] } });
		expect(props.onSelectTextureFile).toHaveBeenCalledWith(file);

		const dropZone = fileInput.closest("label") as HTMLElement;
		fireEvent.dragEnter(dropZone);
		expect(props.onDragTextureFile).toHaveBeenCalledTimes(1);
		fireEvent.dragLeave(dropZone);
		expect(props.onLeaveTextureDropZone).toHaveBeenCalledTimes(1);
		fireEvent.drop(dropZone, {
			dataTransfer: { files: [file] },
		});
		expect(props.onDropTextureFile).toHaveBeenCalledTimes(1);
	});
});
