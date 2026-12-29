import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
	baseProfiles,
	buttonByText,
	cursorPage,
	firstEnabledButton,
	openTextureManager,
	pngFile,
	renderPage,
	texture,
	topDialog,
	uploadedTexture,
} from "@/pages/account/minecraft-profiles-page/testSupport";
import { profileTextureStore } from "@/stores/profileTextureStore";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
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

const detectTextureMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/minecraftTextureDetection", () => ({
	detectMinecraftTextureFromFile: detectTextureMock,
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

function wardrobePage(items: ReturnType<typeof uploadedTexture>[] = []): {
	items: ReturnType<typeof uploadedTexture>[];
	limit: number;
	next_cursor: null;
	total: number;
} {
	return { items, limit: 50, next_cursor: null, total: items.length };
}

async function openUploadDialog(manager: HTMLElement, slot: "skin" | "cape") {
	if (slot === "cape") {
		fireEvent.click(
			within(manager).getByRole("button", { name: "wardrobe.type.cape" }),
		);
	}
	fireEvent.click(buttonByText(manager, "profiles.uploadToWardrobeAction"));
	return topDialog();
}

describe("MinecraftProfilesPage texture dialogs", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		detectTextureMock.mockReset();
		detectTextureMock.mockResolvedValue(null);
		// The profile texture cache is a module-level singleton; without this
		// reset one test's loader results would leak into the next.
		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			cursorPage(baseProfiles),
		);
		yggdrasilServiceMock.listProfileTextures.mockResolvedValue([]);
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(wardrobePage());
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValue(
			uploadedTexture(),
		);
		yggdrasilServiceMock.bindProfileTexture.mockResolvedValue(texture());
		yggdrasilServiceMock.unbindProfileTexture.mockResolvedValue(undefined);
	});

	it("uploads a skin to the wardrobe without binding it to the profile", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "skin");

		expect(
			within(uploadDialog).getByText("wardrobe.uploadTitle"),
		).toBeInTheDocument();
		expect(
			within(uploadDialog).getByText("wardrobe.uploadDescription"),
		).toBeInTheDocument();
		expect(
			within(uploadDialog).getByLabelText("wardrobe.textureName"),
		).toBeInTheDocument();
		expect(
			within(uploadDialog).getByText("profiles.textureType"),
		).toBeInTheDocument();

		const file = pngFile();
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [file] },
		});
		await within(uploadDialog).findByText("profiles.selectedFileLabel");
		fireEvent.click(buttonByText(uploadDialog, "common.upload"));

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file,
				model: "default",
				textureType: "skin",
			});
		});
		expect(yggdrasilServiceMock.bindProfileTexture).not.toHaveBeenCalled();
		expect(toastMock.success).toHaveBeenCalledWith(
			"profiles.uploadToWardrobeToast",
		);
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{ limit: 50, texture_type: "skin" },
				expect.any(AbortSignal),
			);
		});
	});

	it("switches to the cape tab and uploads a cape without binding it", async () => {
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValueOnce(
			uploadedTexture({ texture_type: "cape" }),
		);
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "cape");

		expect(
			within(uploadDialog).getByText("wardrobe.uploadDescription"),
		).toBeInTheDocument();
		const file = pngFile(64, 32, "cape.png");
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [file] },
		});
		await within(uploadDialog).findByText("profiles.selectedFileLabel");
		fireEvent.click(buttonByText(uploadDialog, "common.upload"));

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file,
				model: "default",
				textureType: "cape",
			});
		});
		expect(yggdrasilServiceMock.bindProfileTexture).not.toHaveBeenCalled();
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{ limit: 50, texture_type: "cape" },
				expect.any(AbortSignal),
			);
		});
	});

	it("rejects skin-only dimensions when uploading from the cape tab", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "cape");
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile(64, 64, "skin-shape.png")] },
		});

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				'profiles.textureUploadInvalidDimensions {"width":64,"height":64,"type":"cape"}',
			);
		});
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();
	});

	it("rejects legacy cape dimensions when uploading from the skin tab", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "skin");
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile(22, 17, "legacy-cape.png")] },
		});

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				'profiles.textureUploadInvalidDimensions {"width":22,"height":17,"type":"skin"}',
			);
		});
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();
	});

	it("auto-detects a skin uploaded from the cape tab", async () => {
		detectTextureMock.mockResolvedValue({
			model: "default",
			textureType: "skin",
		});
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "cape");
		const file = pngFile(64, 64, "skin.png");
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [file] },
		});
		await within(uploadDialog).findByText("profiles.selectedFileLabel");
		fireEvent.click(buttonByText(uploadDialog, "common.upload"));

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file,
				model: "default",
				textureType: "skin",
			});
		});
	});

	it("uploads a skin through the drag-and-drop area and shows drop hover feedback", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "skin");
		const dropZone = within(uploadDialog)
			.getByText("profiles.fileDropTitle")
			.closest("label");
		expect(dropZone).not.toBeNull();
		const file = pngFile();
		const dataTransfer = {
			files: {
				0: file,
				length: 1,
				item: (index: number) => (index === 0 ? file : null),
			},
		};

		fireEvent.dragEnter(dropZone as HTMLLabelElement, { dataTransfer });
		expect(
			within(uploadDialog).getByText("profiles.fileDropActiveTitle"),
		).toBeInTheDocument();
		fireEvent.dragLeave(dropZone as HTMLLabelElement);
		expect(
			within(uploadDialog).getByText("profiles.fileDropTitle"),
		).toBeInTheDocument();

		fireEvent.dragEnter(dropZone as HTMLLabelElement, { dataTransfer });
		fireEvent.drop(dropZone as HTMLLabelElement, { dataTransfer });
		expect(
			await within(uploadDialog).findByText("profiles.selectedFileLabel"),
		).toBeInTheDocument();
		expect(within(uploadDialog).getByText("skin.png")).toBeInTheDocument();
		fireEvent.click(buttonByText(uploadDialog, "common.upload"));

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file,
				model: "default",
				textureType: "skin",
			});
		});
		expect(yggdrasilServiceMock.bindProfileTexture).not.toHaveBeenCalled();
	});

	it("does not submit texture upload until a file is selected", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "skin");
		expect(buttonByText(uploadDialog, "common.upload")).toBeDisabled();
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();
	});

	it("rejects invalid texture dimensions before uploading", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");
		const uploadDialog = await openUploadDialog(manager, "skin");
		fireEvent.change(within(uploadDialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile(63, 64)] },
		});

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				'profiles.textureUploadInvalidDimensions {"width":63,"height":64,"type":"skin"}',
			);
		});
		expect(buttonByText(uploadDialog, "common.upload")).toBeDisabled();
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();
	});

	it("binds an existing wardrobe texture to the active slot", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([
				uploadedTexture({ id: 42, name: "Summer skin", texture_type: "skin" }),
			]),
		);
		await renderPage();
		const manager = await openTextureManager("profile-one");

		const wardrobeItem = await within(manager).findByRole("button", {
			name: 'profiles.bindTextureActionFor {"name":"Summer skin"}',
		});
		yggdrasilServiceMock.listProfileTextures.mockClear();
		fireEvent.click(wardrobeItem);

		await waitFor(() => {
			expect(yggdrasilServiceMock.bindProfileTexture).toHaveBeenCalledWith({
				textureId: 42,
				textureType: "skin",
				uuid: "profile-one",
			});
		});
		expect(toastMock.success).toHaveBeenCalledWith("profiles.bindTextureToast");
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfileTextures).toHaveBeenCalledWith(
				"profile-one",
				expect.any(AbortSignal),
			);
		});
	});

	it("shows a friendly empty state when the wardrobe has no textures for the slot", async () => {
		await renderPage();
		const manager = await openTextureManager("profile-one");

		expect(
			await within(manager).findByText(
				'profiles.wardrobeEmptyForType {"type":"wardrobe.type.skin"}',
			),
		).toBeInTheDocument();
	});

	it("unbinds an existing texture and reloads profile textures", async () => {
		yggdrasilServiceMock.listProfileTextures.mockResolvedValueOnce([
			texture({ id: 7, texture_type: "skin" }),
		]);
		await renderPage();
		const manager = await openTextureManager("profile-one");

		// Drop the boot-time calls so the refresh assertion below can only be
		// satisfied by a request the unbind mutation itself triggers.
		yggdrasilServiceMock.listProfileTextures.mockClear();
		fireEvent.click(
			firstEnabledButton(manager, /profiles.unbindTextureAction/),
		);
		const deleteDialog = topDialog();
		fireEvent.click(buttonByText(deleteDialog, "profiles.unbindTextureAction"));

		await waitFor(() => {
			expect(yggdrasilServiceMock.unbindProfileTexture).toHaveBeenCalledWith({
				textureType: "skin",
				uuid: "profile-one",
			});
		});
		expect(toastMock.success).toHaveBeenCalledWith("profiles.deleteSuccess");
		// The unbind mutation must force-refresh the mutated profile's textures
		// past the cache TTL.
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfileTextures).toHaveBeenCalledWith(
				"profile-one",
				expect.any(AbortSignal),
			);
		});
	});
});
