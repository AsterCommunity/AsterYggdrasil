import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useTextureWardrobePageController } from "@/pages/account/texture-wardrobe-page/useTextureWardrobePageController";
import { useAuthStore } from "@/stores/authStore";
import { profileTextureStore } from "@/stores/profileTextureStore";
import { textureTagStore } from "@/stores/textureTagStore";
import type {
	MinecraftTextureTagInfo,
	MinecraftWardrobeTextureMetadata,
	MinecraftWardrobeTexturePage,
	TextureTagSearchMethod,
	YggdrasilProfile,
	YggdrasilProfilePage,
} from "@/types/api";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const yggdrasilServiceMock = vi.hoisted(() => ({
	bindProfileTexture: vi.fn(),
	deleteWardrobeTexture: vi.fn(),
	listProfileTextures: vi.fn(),
	listProfiles: vi.fn(),
	listTextureLibraryTagsPage: vi.fn(),
	listWardrobeTextures: vi.fn(),
	replaceWardrobeTextureTags: vi.fn(),
	submitTextureLibraryReview: vi.fn(),
	updateWardrobeTexture: vi.fn(),
	uploadWardrobeTexture: vi.fn(),
	withdrawTextureLibrarySubmission: vi.fn(),
}));

const detectTextureMock = vi.hoisted(() => vi.fn());
const validateTextureMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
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

vi.mock("@/lib/minecraftTextureDetection", () => ({
	detectMinecraftTextureFromFile: detectTextureMock,
}));

vi.mock("@/lib/minecraftTextureValidation", () => ({
	validateMinecraftTextureFile: validateTextureMock,
}));

const originalRefreshQuotas = useAuthStore.getState().refreshQuotas;

function profile(id: string, name: string): YggdrasilProfile {
	return { id, name, properties: [] };
}

function profilePage(items: YggdrasilProfile[]): YggdrasilProfilePage {
	return { items, limit: 10, next_cursor: null, total: items.length };
}

function tag(
	overrides: Partial<MinecraftTextureTagInfo> = {},
): MinecraftTextureTagInfo {
	return {
		color: "#334455",
		created_at: "2026-01-01T00:00:00Z",
		id: 3,
		name: "Featured",
		sort_order: 1,
		updated_at: "2026-01-01T00:00:00Z",
		...overrides,
	};
}

function tagPage(items: MinecraftTextureTagInfo[] = [tag()]) {
	return { items, limit: 30, next_cursor: null, total: items.length };
}

function texture(
	overrides: Partial<MinecraftWardrobeTextureMetadata> = {},
): MinecraftWardrobeTextureMetadata {
	return {
		created_at: "2026-01-01T00:00:00Z",
		display_name: null,
		file_size: 128,
		hash: "skin-texture-hash-0001",
		height: 64,
		id: 7,
		library_status: "private",
		mime_type: "image/png",
		name: "skin-texture-has",
		tags: [],
		texture_model: "default",
		texture_type: "skin",
		updated_at: "2026-01-01T00:00:00Z",
		url: "/textures/skin.png",
		width: 64,
		...overrides,
	};
}

function wardrobePage(
	items: MinecraftWardrobeTextureMetadata[],
	total = items.length,
): MinecraftWardrobeTexturePage {
	return { items, limit: 10, next_cursor: null, total };
}

function pngFile(name = "skin.png", type = "image/png") {
	return new File([new Uint8Array(24)], name, { type });
}

function formEvent(values: Record<string, string> = {}) {
	const form = document.createElement("form");
	for (const [name, value] of Object.entries(values)) {
		const input = document.createElement("input");
		input.name = name;
		input.value = value;
		form.appendChild(input);
	}
	return {
		preventDefault: vi.fn(),
		currentTarget: form,
	} as unknown as Parameters<
		ReturnType<typeof useTextureWardrobePageController>["uploadTexture"]
	>[0];
}

function canceledError() {
	return Object.assign(new Error("canceled"), { name: "AbortError" });
}

async function renderController() {
	const utils = renderHook(() => useTextureWardrobePageController());
	await waitFor(() => {
		expect(utils.result.current.loading).toBe(false);
	});
	return utils;
}

describe("useTextureWardrobePageController boundary", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		detectTextureMock.mockReset();
		detectTextureMock.mockResolvedValue(null);
		validateTextureMock.mockReset();
		validateTextureMock.mockResolvedValue({ ok: true });
		textureTagStore.clearTextureTagPages();
		textureTagStore.clearPublicTextureTagPages();
		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			profilePage([profile("profile-one", "ProfileOne")]),
		);
		yggdrasilServiceMock.listProfileTextures.mockResolvedValue([]);
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([texture()]),
		);
		yggdrasilServiceMock.listTextureLibraryTagsPage.mockResolvedValue(
			tagPage(),
		);
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValue(
			texture({ id: 9, texture_type: "cape", url: "/textures/uploaded.png" }),
		);
		yggdrasilServiceMock.updateWardrobeTexture.mockResolvedValue(
			texture({ display_name: "Edited Skin", id: 7, name: "Edited Skin" }),
		);
		yggdrasilServiceMock.replaceWardrobeTextureTags.mockResolvedValue(
			texture({
				display_name: "Edited Skin",
				id: 7,
				name: "Edited Skin",
				tags: [tag()],
			}),
		);
		yggdrasilServiceMock.bindProfileTexture.mockResolvedValue(undefined);
		yggdrasilServiceMock.deleteWardrobeTexture.mockResolvedValue(undefined);
		yggdrasilServiceMock.submitTextureLibraryReview.mockResolvedValue(
			texture({ id: 7, library_status: "published" }),
		);
		yggdrasilServiceMock.withdrawTextureLibrarySubmission.mockResolvedValue(
			texture({ id: 7, library_status: "private" }),
		);
		useAuthStore.setState({ user: null });
	});

	afterEach(() => {
		useAuthStore.setState({
			refreshQuotas: originalRefreshQuotas,
			user: null,
		});
	});

	it("clears dialog state only after each dialog has closed", async () => {
		const { result } = await renderController();

		// Upload state resets only once the dialog is closed.
		act(() => {
			result.current.openUploadDialog("cape");
			result.current.dispatch({ type: "uploadName", value: "Named" });
		});
		expect(result.current.uploadDialogOpen).toBe(true);
		expect(result.current.textureType).toBe("cape");
		act(() => {
			result.current.clearUploadDialogStateAfterClose();
		});
		expect(result.current.uploadName).toBe("Named");

		act(() => {
			result.current.setUploadDialogOpen(false);
		});
		act(() => {
			result.current.clearUploadDialogStateAfterClose();
		});
		expect(result.current.uploadName).toBe("");

		// Edit state resets only after editDialogOpen becomes false.
		act(() => {
			result.current.openEditDialog(texture({ tags: [tag()] }));
		});
		expect(result.current.editDialogOpen).toBe(true);
		expect(result.current.editTagIds).toEqual([3]);
		act(() => {
			result.current.setEditTagQuery("featured");
			result.current.clearEditDialogStateAfterClose();
		});
		expect(result.current.editTexture?.id).toBe(7);
		expect(result.current.editTagQuery).toBe("featured");

		act(() => {
			result.current.dispatch({ type: "editDialogOpen", value: false });
		});
		act(() => {
			result.current.clearEditDialogStateAfterClose();
		});
		expect(result.current.editTexture).toBeNull();
		expect(result.current.editTagIds).toEqual([]);
		expect(result.current.editTagQuery).toBe("");

		// Bind and delete dialogs keep state while open, then clear on close.
		act(() => {
			result.current.openBindDialog(texture());
			result.current.dispatch({ type: "profileQuery", value: "one" });
		});
		expect(result.current.dialogOpen).toBe(true);
		act(() => {
			result.current.clearBindDialogStateAfterClose();
		});
		expect(result.current.profileQuery).toBe("one");
		act(() => {
			result.current.dispatch({ type: "dialogOpen", value: false });
		});
		act(() => {
			result.current.clearBindDialogStateAfterClose();
		});
		expect(result.current.profileQuery).toBe("");

		act(() => {
			result.current.openDeleteDialog(texture());
		});
		expect(result.current.deleteDialogOpen).toBe(true);
		expect(result.current.deleteTexture?.id).toBe(7);
		act(() => {
			result.current.clearDeleteDialogStateAfterClose();
		});
		expect(result.current.deleteTexture?.id).toBe(7);
		act(() => {
			result.current.dispatch({ type: "deleteDialogOpen", value: false });
		});
		act(() => {
			result.current.clearDeleteDialogStateAfterClose();
		});
		expect(result.current.deleteTexture).toBeNull();
	});

	it("loads profiles, filters them by name or id, and surfaces profile load errors", async () => {
		yggdrasilServiceMock.listProfiles.mockRejectedValueOnce(
			new Error("profiles down"),
		);
		const { result } = await renderController();

		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("profiles down");
		});
		expect(result.current.profiles).toEqual([]);

		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			profilePage([profile("p-1", "ProfileOne"), profile("p-2", "OtherName")]),
		);
		await act(async () => {
			result.current.dispatch({ type: "dialogOpen", value: false });
		});
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(result.current.profiles).toHaveLength(2);
			expect(result.current.selectedProfileId).toBe("p-1");
		});

		act(() => {
			result.current.dispatch({ type: "profileQuery", value: "OTHER" });
		});
		expect(result.current.filteredProfiles.map((p) => p.id)).toEqual(["p-2"]);
		act(() => {
			result.current.dispatch({ type: "profileQuery", value: "p-1" });
		});
		expect(result.current.filteredProfiles.map((p) => p.id)).toEqual(["p-1"]);
		act(() => {
			result.current.dispatch({ type: "profileQuery", value: "   " });
		});
		expect(result.current.filteredProfiles).toHaveLength(2);
	});

	it("loads profile skin URLs and tolerates per-profile failures and cancellation", async () => {
		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			profilePage([profile("p-1", "ProfileOne"), profile("p-2", "ProfileTwo")]),
		);
		yggdrasilServiceMock.listProfileTextures.mockImplementation(
			async (id: string) => {
				if (id === "p-1") {
					return [
						{
							...texture({ url: "/textures/skin.png" }),
							source: "bound",
						},
					];
				}
				throw new Error("texture lookup failed");
			},
		);
		const { result } = await renderController();

		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(result.current.profileSkinUrls).toEqual({
				"p-1": "/textures/skin.png",
				"p-2": null,
			});
		});

		// Close and reopen so the effect re-runs; one profile's request is canceled.
		await act(async () => {
			result.current.dispatch({ type: "dialogOpen", value: false });
		});
		profileTextureStore.clearProfileTextures();
		yggdrasilServiceMock.listProfileTextures.mockImplementation(
			async (id: string) => {
				if (id === "p-2") throw canceledError();
				return [];
			},
		);
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(yggdrasilServiceMock.listProfileTextures).toHaveBeenCalledTimes(4);
		});
		// The canceled request aborts the whole snapshot update.
		expect(result.current.profileSkinUrls).toEqual({
			"p-1": "/textures/skin.png",
			"p-2": null,
		});
	});

	it("handles bind success, fallback profile label, and bind errors", async () => {
		const invalidateSpy = vi.spyOn(
			profileTextureStore,
			"invalidateProfileTextures",
		);
		const { result } = await renderController();

		// Without an active texture or profile id, bind is a no-op.
		await act(async () => {
			await result.current.bindTexture();
		});
		expect(yggdrasilServiceMock.bindProfileTexture).not.toHaveBeenCalled();

		yggdrasilServiceMock.listProfiles.mockResolvedValue(
			profilePage([profile("p-1", "ProfileOne")]),
		);
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(result.current.profiles).toHaveLength(1);
		});

		await act(async () => {
			await result.current.bindTexture();
		});
		expect(yggdrasilServiceMock.bindProfileTexture).toHaveBeenCalledWith({
			textureId: 7,
			textureType: "skin",
			uuid: "p-1",
		});
		expect(invalidateSpy).toHaveBeenCalledWith("p-1");
		expect(toastMock.success).toHaveBeenCalledWith(
			'wardrobe.bindSuccess {"name":"ProfileOne"}',
		);
		expect(result.current.dialogOpen).toBe(false);

		// Unknown profile id falls back to the UUID as the label.
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await waitFor(() => {
			expect(result.current.dialogOpen).toBe(true);
		});
		act(() => {
			result.current.dispatch({
				type: "selectedProfileId",
				value: "unknown-id",
			});
		});
		await act(async () => {
			await result.current.bindTexture();
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			'wardrobe.bindSuccess {"name":"unknown-id"}',
		);

		// A rejected bind leaves the dialog open and reports the error.
		yggdrasilServiceMock.bindProfileTexture.mockRejectedValueOnce(
			new Error("bind failed"),
		);
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await act(async () => {
			await result.current.bindTexture();
		});
		expect(toastMock.error).toHaveBeenCalledWith("bind failed");
		expect(result.current.dialogOpen).toBe(true);
		invalidateSpy.mockRestore();
	});

	it("validates and selects files, handles drag/drop, and chooses upload defaults", async () => {
		const { result } = await renderController();
		const file = pngFile("cape.png");

		// Clearing the input clears the selected file.
		act(() => {
			result.current.dispatch({ type: "file", value: file });
		});
		await act(async () => {
			await result.current.selectTextureFile(null);
		});
		expect(result.current.file).toBeNull();

		// Invalid selection reports the validation key and clears the file.
		detectTextureMock.mockResolvedValueOnce({
			model: null,
			textureType: "cape",
		});
		validateTextureMock.mockResolvedValueOnce({
			key: "profiles.textureUploadInvalidDimensions",
			ok: false,
			values: { height: 12 },
		});
		await act(async () => {
			await result.current.selectTextureFile(file);
		});
		expect(result.current.textureType).toBe("cape");
		expect(result.current.file).toBeNull();
		expect(toastMock.error).toHaveBeenCalledWith(
			'profiles.textureUploadInvalidDimensions {"height":12}',
		);

		// Valid selection keeps the file.
		detectTextureMock.mockResolvedValueOnce(null);
		validateTextureMock.mockResolvedValueOnce({ ok: true });
		await act(async () => {
			await result.current.selectTextureFile(file);
		});
		expect(result.current.file).toBe(file);

		// Drag state and drop selection.
		const dragEvent = {
			preventDefault: vi.fn(),
		} as unknown as Parameters<
			ReturnType<typeof useTextureWardrobePageController>["dragTextureFile"]
		>[0];
		act(() => {
			result.current.dragTextureFile(dragEvent);
		});
		expect(dragEvent.preventDefault).toHaveBeenCalled();
		expect(result.current.dragActive).toBe(true);
		act(() => {
			result.current.leaveTextureDropZone();
		});
		expect(result.current.dragActive).toBe(false);

		detectTextureMock.mockResolvedValueOnce(null);
		validateTextureMock.mockResolvedValueOnce({ ok: true });
		const dropEvent = {
			preventDefault: vi.fn(),
			dataTransfer: { files: { item: () => file } },
		} as unknown as Parameters<
			ReturnType<typeof useTextureWardrobePageController>["dropTextureFile"]
		>[0];
		await act(async () => {
			result.current.dragTextureFile(dragEvent);
			result.current.dropTextureFile(dropEvent);
		});
		expect(dropEvent.preventDefault).toHaveBeenCalled();
		expect(result.current.dragActive).toBe(false);
		expect(result.current.file).toBe(file);

		// Upload defaults follow the active type filter.
		act(() => {
			result.current.selectTextureTypeFilter("cape");
		});
		expect(result.current.textureTypeFilter).toBe("cape");
		expect(result.current.textureType).toBe("cape");
		act(() => {
			result.current.openUploadDialog();
		});
		expect(result.current.uploadDialogOpen).toBe(true);
		expect(result.current.textureType).toBe("cape");
		expect(result.current.file).toBeNull();
		expect(result.current.uploadName).toBe("");
		act(() => {
			result.current.selectTextureTypeFilter("all");
		});
		expect(result.current.textureType).toBe("skin");
		act(() => {
			result.current.openUploadDialog();
		});
		expect(result.current.textureType).toBe("skin");
	});

	it("guards uploads by file and quota, updates filters on success, and reports errors", async () => {
		const refreshQuotas = vi.fn().mockResolvedValue(undefined);
		useAuthStore.setState({
			refreshQuotas,
			user: {
				quotas: {
					max_profiles: 0,
					max_textures: 2,
					remaining_profiles: null,
					remaining_textures: 0,
					used_profiles: 0,
					used_textures: 2,
				},
			} as never,
		});
		const { result } = await renderController();
		const file = pngFile();

		// No file: nothing happens.
		await act(async () => {
			await result.current.uploadTexture(formEvent());
		});
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();
		expect(toastMock.error).not.toHaveBeenCalled();

		// Quota reached blocks the upload.
		act(() => {
			result.current.dispatch({ type: "file", value: file });
		});
		await act(async () => {
			await result.current.uploadTexture(formEvent());
		});
		expect(toastMock.error).toHaveBeenCalledWith("wardrobe.quotaReachedToast");
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();

		// With quota available, failed validation blocks the request.
		act(() => {
			useAuthStore.setState({
				user: {
					quotas: {
						max_profiles: 0,
						max_textures: 2,
						remaining_profiles: null,
						remaining_textures: 1,
						used_profiles: 0,
						used_textures: 1,
					},
				} as never,
			});
		});
		toastMock.error.mockClear();
		validateTextureMock.mockResolvedValueOnce({
			key: "errors.bad",
			ok: false,
		});
		await act(async () => {
			await result.current.uploadTexture(formEvent());
		});
		expect(toastMock.error).toHaveBeenCalledWith("errors.bad");
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();

		// Successful upload under a concrete type filter updates the filter.
		act(() => {
			result.current.selectTextureTypeFilter("cape");
		});
		act(() => {
			result.current.dispatch({ type: "file", value: file });
		});
		validateTextureMock.mockResolvedValueOnce({ ok: true });
		const listCallsBefore =
			yggdrasilServiceMock.listWardrobeTextures.mock.calls.length;
		await act(async () => {
			await result.current.uploadTexture(formEvent());
		});
		expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
			file,
			model: "default",
			name: "",
			textureType: "cape",
		});
		expect(toastMock.success).toHaveBeenCalledWith("wardrobe.uploadSuccess");
		expect(refreshQuotas).toHaveBeenCalled();
		expect(result.current.uploadDialogOpen).toBe(false);
		expect(result.current.file).toBeNull();
		expect(result.current.activeTexture?.id).toBe(9);
		expect(result.current.textureTypeFilter).toBe("cape");
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures.mock.calls.length,
			).toBeGreaterThan(listCallsBefore);
		});

		// Upload failure surfaces the server message.
		act(() => {
			result.current.openUploadDialog("skin");
		});
		act(() => {
			result.current.dispatch({ type: "file", value: file });
		});
		validateTextureMock.mockResolvedValueOnce({ ok: true });
		yggdrasilServiceMock.uploadWardrobeTexture.mockRejectedValueOnce(
			new Error("upload failed"),
		);
		await act(async () => {
			await result.current.uploadTexture(formEvent());
		});
		expect(toastMock.error).toHaveBeenCalledWith("upload failed");
		expect(result.current.submitting).toBe(false);
	});

	it("saves edit metadata and tags, retries only the remaining tag write, and guards late sessions", async () => {
		const { result } = await renderController();

		// No edit texture: no-op.
		await act(async () => {
			await result.current.updateWardrobeTexture(
				formEvent({ name: "ignored", texture_model: "default" }),
			);
		});
		expect(yggdrasilServiceMock.updateWardrobeTexture).not.toHaveBeenCalled();

		// Metadata error keeps the dialog open.
		act(() => {
			result.current.openEditDialog(texture({ tags: [tag()] }));
		});
		yggdrasilServiceMock.updateWardrobeTexture.mockRejectedValueOnce(
			new Error("metadata failed"),
		);
		await act(async () => {
			await result.current.updateWardrobeTexture(
				formEvent({ name: "Broken", texture_model: "default" }),
			);
		});
		expect(toastMock.error).toHaveBeenCalledWith("metadata failed");
		expect(result.current.editDialogOpen).toBe(true);

		// Tag error after metadata success applies metadata and retries tags only.
		act(() => {
			result.current.toggleEditTag(3);
		});
		expect(result.current.editTagIds).toEqual([]);
		act(() => {
			result.current.toggleEditTag(4);
			result.current.toggleEditTag(4);
			result.current.toggleEditTag(3);
		});
		expect(result.current.editTagIds).toEqual([3]);

		yggdrasilServiceMock.replaceWardrobeTextureTags.mockRejectedValueOnce(
			new Error("tag failed"),
		);
		await act(async () => {
			await result.current.updateWardrobeTexture(
				formEvent({ name: "Edited Skin", texture_model: "slim" }),
			);
		});
		expect(toastMock.error).toHaveBeenCalledWith("tag failed");
		expect(result.current.editDialogOpen).toBe(true);
		const updateCallsAfterFirst =
			yggdrasilServiceMock.updateWardrobeTexture.mock.calls.length;
		expect(updateCallsAfterFirst).toBeGreaterThan(0);

		yggdrasilServiceMock.replaceWardrobeTextureTags.mockResolvedValueOnce(
			texture({
				display_name: "Edited Skin",
				id: 7,
				name: "Edited Skin",
				tags: [tag()],
			}),
		);
		await act(async () => {
			await result.current.updateWardrobeTexture(
				formEvent({ name: "Edited Skin", texture_model: "slim" }),
			);
		});
		expect(yggdrasilServiceMock.updateWardrobeTexture.mock.calls.length).toBe(
			updateCallsAfterFirst,
		);
		expect(result.current.editDialogOpen).toBe(false);
		expect(toastMock.success).toHaveBeenCalledWith("wardrobe.editSuccess");
		await waitFor(() => {
			expect(result.current.textureList.items[0]?.display_name).toBe(
				"Edited Skin",
			);
		});

		// Cape edits omit the texture model from the request.
		act(() => {
			result.current.openEditDialog(texture({ id: 8, texture_type: "cape" }));
		});
		yggdrasilServiceMock.updateWardrobeTexture.mockResolvedValueOnce(
			texture({ id: 8, texture_type: "cape" }),
		);
		yggdrasilServiceMock.replaceWardrobeTextureTags.mockResolvedValueOnce(
			texture({ id: 8, texture_type: "cape", tags: [] }),
		);
		await act(async () => {
			await result.current.updateWardrobeTexture(
				formEvent({ name: "Cape", texture_model: "slim" }),
			);
		});
		expect(yggdrasilServiceMock.updateWardrobeTexture).toHaveBeenLastCalledWith(
			8,
			{ display_name: "Cape" },
		);
	});

	it("ignores a late edit completion that belongs to an older dialog session", async () => {
		let resolveMetadata:
			| ((value: MinecraftWardrobeTextureMetadata) => void)
			| null = null;
		yggdrasilServiceMock.updateWardrobeTexture.mockReturnValueOnce(
			new Promise<MinecraftWardrobeTextureMetadata>((resolve) => {
				resolveMetadata = resolve;
			}),
		);
		const { result } = await renderController();
		const textureValue = texture({ tags: [tag()] });

		act(() => {
			result.current.openEditDialog(textureValue);
		});
		let pending: Promise<void> | null = null;
		act(() => {
			pending = result.current.updateWardrobeTexture(
				formEvent({ name: "First Session", texture_model: "default" }),
			);
		});
		// Close and reopen the dialog before the first save resolves.
		act(() => {
			result.current.dispatch({ type: "editDialogOpen", value: false });
		});
		act(() => {
			result.current.openEditDialog(textureValue);
		});
		expect(result.current.editDialogOpen).toBe(true);

		await act(async () => {
			resolveMetadata?.(texture({ display_name: "First Session", id: 7 }));
			await pending;
		});
		// The stale close does not dismiss the newer session's dialog.
		expect(result.current.editDialogOpen).toBe(true);
		expect(result.current.submitting).toBe(false);
	});

	it("deletes textures, submits and withdraws library items, and reports errors", async () => {
		const refreshQuotas = vi.fn().mockResolvedValue(undefined);
		useAuthStore.setState({ refreshQuotas });
		const { result } = await renderController();

		// No delete texture: no-op.
		await act(async () => {
			await result.current.deleteWardrobeTexture();
		});
		expect(yggdrasilServiceMock.deleteWardrobeTexture).not.toHaveBeenCalled();

		act(() => {
			result.current.dispatch({ type: "activeTexture", value: texture() });
			result.current.openDeleteDialog(texture());
		});
		const listCallsBefore =
			yggdrasilServiceMock.listWardrobeTextures.mock.calls.length;
		await act(async () => {
			await result.current.deleteWardrobeTexture();
		});
		expect(yggdrasilServiceMock.deleteWardrobeTexture).toHaveBeenCalledWith(7);
		expect(result.current.activeTexture).toBeNull();
		expect(result.current.deleteDialogOpen).toBe(false);
		expect(toastMock.success).toHaveBeenCalledWith("wardrobe.deleteSuccess");
		expect(refreshQuotas).toHaveBeenCalled();
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures.mock.calls.length,
			).toBeGreaterThan(listCallsBefore);
		});

		// Delete error keeps the dialog open.
		act(() => {
			result.current.openDeleteDialog(texture());
		});
		yggdrasilServiceMock.deleteWardrobeTexture.mockRejectedValueOnce(
			new Error("delete failed"),
		);
		await act(async () => {
			await result.current.deleteWardrobeTexture();
		});
		expect(toastMock.error).toHaveBeenCalledWith("delete failed");
		expect(result.current.deleteDialogOpen).toBe(true);

		// Library submission success (published) and failures.
		await act(async () => {
			await result.current.submitTextureLibrary(texture());
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"wardrobe.librarySubmitSuccessPublished",
		);
		toastMock.success.mockClear();
		toastMock.error.mockClear();
		yggdrasilServiceMock.submitTextureLibraryReview.mockRejectedValueOnce(
			new Error("submit failed"),
		);
		await act(async () => {
			await result.current.submitTextureLibrary(texture());
		});
		expect(toastMock.error).toHaveBeenCalledWith("submit failed");

		// Library withdrawal success and failure.
		await act(async () => {
			await result.current.withdrawTextureLibrary(texture());
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"wardrobe.libraryWithdrawSuccess",
		);
		yggdrasilServiceMock.withdrawTextureLibrarySubmission.mockRejectedValueOnce(
			new Error("withdraw failed"),
		);
		await act(async () => {
			await result.current.withdrawTextureLibrary(texture());
		});
		expect(toastMock.error).toHaveBeenCalledWith("withdraw failed");
	});

	it("clears filters, changes tag search method, and debounces draft tag ids", async () => {
		const { result } = await renderController();

		act(() => {
			result.current.setDraftTagIds([3]);
			result.current.selectTextureTypeFilter("cape");
			result.current.dispatch({ type: "activeTexture", value: texture() });
			result.current.changeTagSearchMethod("any" as TextureTagSearchMethod);
		});
		expect(result.current.tagSearchMethod).toBe("any");
		expect(result.current.activeTexture).toBeNull();

		await waitFor(
			() => {
				const lastArgs =
					yggdrasilServiceMock.listWardrobeTextures.mock.calls.at(-1)?.[0];
				expect(lastArgs?.tag_ids).toEqual([3]);
			},
			{ timeout: 1500 },
		);

		// Setting an equal array keeps the previous reference; a new draft
		// reaches the list query after the debounce.
		act(() => {
			result.current.setDraftTagIds([3]);
		});
		act(() => {
			result.current.setDraftTagIds([4]);
		});
		await waitFor(
			() => {
				const lastArgs =
					yggdrasilServiceMock.listWardrobeTextures.mock.calls.at(-1)?.[0];
				expect(lastArgs?.tag_ids).toEqual([4]);
			},
			{ timeout: 1500 },
		);

		act(() => {
			result.current.clearFilters();
		});
		expect(result.current.draftTagIds).toEqual([]);
		expect(result.current.textureTypeFilter).toBe("all");
		expect(result.current.activeTexture).toBeNull();
	});

	it("toasts list load failures and ignores canceled profile loads", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockRejectedValueOnce(
			new Error("list failed"),
		);
		const { result, unmount } = renderHook(() =>
			useTextureWardrobePageController(),
		);
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("list failed");
		});

		toastMock.error.mockClear();
		yggdrasilServiceMock.listProfiles.mockRejectedValueOnce(canceledError());
		await act(async () => {
			result.current.openBindDialog(texture());
		});
		await act(async () => {
			await new Promise((resolve) => setTimeout(resolve, 0));
		});
		expect(toastMock.error).not.toHaveBeenCalled();

		unmount();
	});
});
