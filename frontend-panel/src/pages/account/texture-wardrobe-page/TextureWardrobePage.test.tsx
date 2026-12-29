import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import TextureWardrobePage from "@/pages/account/texture-wardrobe-page/TextureWardrobePage";
import { useAuthStore } from "@/stores/authStore";
import { textureTagStore } from "@/stores/textureTagStore";
import type {
	MinecraftWardrobeTextureMetadata,
	MinecraftWardrobeTexturePage,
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
	listTextureLibraryTagsPage: vi.fn(),
	listProfileTextures: vi.fn(),
	listProfiles: vi.fn(),
	listWardrobeTextures: vi.fn(),
	replaceWardrobeTextureTags: vi.fn(),
	submitTextureLibraryReview: vi.fn(),
	withdrawTextureLibrarySubmission: vi.fn(),
	updateWardrobeTexture: vi.fn(),
	uploadWardrobeTexture: vi.fn(),
}));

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

const detectTextureMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/minecraftTextureDetection", () => ({
	detectMinecraftTextureFromFile: detectTextureMock,
}));

vi.mock("@/components/yggdrasil/MinecraftPreview", () => ({
	MinecraftPreview: ({
		capeUrl,
		label,
		playerName,
		skinUrl,
	}: {
		capeUrl?: string | null;
		label: string;
		playerName?: string | null;
		skinUrl?: string | null;
	}) => (
		<div data-testid="minecraft-preview">
			<span>{label}</span>
			<span>{playerName}</span>
			<span>{skinUrl}</span>
			<span>{capeUrl}</span>
		</div>
	),
}));

function profile(id: string, name: string): YggdrasilProfile {
	return { id, name, properties: [] };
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

function textureTags() {
	return [
		{
			color: "#228855",
			created_at: "2026-01-01T00:00:00Z",
			id: 3,
			name: "Featured",
			sort_order: 1,
			updated_at: "2026-01-01T00:00:00Z",
		},
		{
			color: "#334455",
			created_at: "2026-01-01T00:00:00Z",
			id: 4,
			name: "Classic",
			sort_order: 2,
			updated_at: "2026-01-01T00:00:00Z",
		},
	];
}

function manyTextureTags(count = 25) {
	return Array.from({ length: count }, (_, index) => ({
		color: index === count - 1 ? "#663399" : "#334455",
		created_at: "2026-01-01T00:00:00Z",
		id: index + 1,
		name: index === count - 1 ? "Rare Nether" : `Classic ${index + 1}`,
		sort_order: index + 1,
		updated_at: "2026-01-01T00:00:00Z",
	}));
}

function rareTextureTag() {
	return manyTextureTags().at(-1) ?? textureTags()[0];
}

function profilePage(items: YggdrasilProfile[]): YggdrasilProfilePage {
	return { items, limit: 10, next_cursor: null, total: items.length };
}

function wardrobePage(
	items: MinecraftWardrobeTextureMetadata[],
	total = items.length,
): MinecraftWardrobeTexturePage {
	return { items, limit: 10, next_cursor: null, total };
}

function wardrobeQuery(overrides = {}) {
	return {
		after_id: undefined,
		after_updated_at: undefined,
		keyword: undefined,
		limit: 10,
		tag_ids: undefined,
		tag_search_method: undefined,
		texture_type: undefined,
		...overrides,
	};
}

function tagPage(items = textureTags(), total = items.length) {
	return { items, limit: 30, next_cursor: null, total };
}

function pngFile(width = 64, height = 64, name = "skin.png") {
	const bytes = new Uint8Array(24);
	bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
	bytes.set([0, 0, 0, 13], 8);
	bytes.set([0x49, 0x48, 0x44, 0x52], 12);
	const view = new DataView(bytes.buffer);
	view.setUint32(16, width);
	view.setUint32(20, height);
	return new File([bytes], name, { type: "image/png" });
}

async function renderPage() {
	render(<TextureWardrobePage />);
	await screen.findByTestId("minecraft-preview");
}

async function selectWardrobeType(value: "skin" | "cape") {
	fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
	fireEvent.click(
		await screen.findByRole("button", { name: `wardrobe.type.${value}` }),
	);
	fireEvent.keyDown(document, { key: "Escape" });
	await waitFor(() => {
		expect(
			screen.queryByTestId("wardrobe-tag-filter-popover"),
		).not.toBeInTheDocument();
	});
}

function topDialog() {
	const dialog = screen
		.getAllByRole("dialog", { hidden: true })
		.filter((element) => !element.hasAttribute("hidden"))
		.at(-1);
	expect(dialog).toBeDefined();
	return dialog as HTMLElement;
}

describe("TextureWardrobePage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		detectTextureMock.mockReset();
		detectTextureMock.mockResolvedValue(null);
		vi.useRealTimers();
		// The tag cache owner is module-level; tests must not inherit entries.
		textureTagStore.clearTextureTagPages();
		textureTagStore.clearPublicTextureTagPages();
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
			texture({
				hash: "uploaded-texture-hash",
				id: 9,
				url: "/textures/uploaded.png",
			}),
		);
		yggdrasilServiceMock.bindProfileTexture.mockResolvedValue(undefined);
		yggdrasilServiceMock.deleteWardrobeTexture.mockResolvedValue(undefined);
		yggdrasilServiceMock.updateWardrobeTexture.mockResolvedValue(
			texture({
				display_name: "Edited Skin",
				id: 7,
				name: "Edited Skin",
			}),
		);
		yggdrasilServiceMock.replaceWardrobeTextureTags.mockResolvedValue(
			texture({
				display_name: "Edited Skin",
				id: 7,
				name: "Edited Skin",
				tags: [textureTags()[0]],
			}),
		);
		yggdrasilServiceMock.submitTextureLibraryReview.mockResolvedValue(
			texture({
				id: 7,
				library_status: "pending_review",
			}),
		);
		yggdrasilServiceMock.withdrawTextureLibrarySubmission.mockResolvedValue(
			texture({
				id: 7,
				library_status: "private",
			}),
		);
	});

	afterEach(() => {
		vi.useRealTimers();
		useAuthStore.setState({ user: null });
	});

	it("loads all wardrobe textures by default and previews them with MinecraftPreview", async () => {
		await renderPage();

		expect(yggdrasilServiceMock.listWardrobeTextures).toHaveBeenCalledWith(
			{
				...wardrobeQuery(),
			},
			expect.any(AbortSignal),
		);
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"/textures/skin.png",
		);
		expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
			"wardrobe.previewTitle",
		);
		const previewImage = document.querySelector(
			'img[src="/textures/skin.png"]',
		);
		expect(previewImage).toHaveAttribute("crossorigin", "anonymous");
	});

	it("switches to cape filtering and passes the cape URL into MinecraftPreview", async () => {
		yggdrasilServiceMock.listWardrobeTextures
			.mockResolvedValueOnce(wardrobePage([texture()]))
			.mockResolvedValueOnce(
				wardrobePage([
					texture({
						hash: "cape-texture-hash-0001",
						height: 17,
						id: 8,
						texture_type: "cape",
						url: "/textures/cape.png",
						width: 22,
					}),
				]),
			);
		await renderPage();

		await selectWardrobeType("cape");

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{
					...wardrobeQuery({ texture_type: "cape" }),
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
				"/textures/cape.png",
			);
		});
	});

	it("searches wardrobe textures on the backend after debounce and shows loading feedback", async () => {
		await renderPage();
		expect(yggdrasilServiceMock.listProfiles).not.toHaveBeenCalled();
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValueOnce(
			wardrobePage([
				texture({
					hash: "searched-texture-hash",
					id: 12,
					url: "/textures/search-result.png",
				}),
			]),
		);

		fireEvent.change(
			screen.getByPlaceholderText("wardrobe.searchPlaceholder"),
			{
				target: { value: "searched" },
			},
		);

		expect(screen.getByTestId("wardrobe-search-spinner")).toBeInTheDocument();
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{
					...wardrobeQuery({ keyword: "searched" }),
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(screen.getByTestId("minecraft-preview")).toHaveTextContent(
				"/textures/search-result.png",
			);
		});
		expect(yggdrasilServiceMock.listProfiles).not.toHaveBeenCalled();
		expect(screen.getByTestId("wardrobe-search-icon")).toBeInTheDocument();
	});

	it("filters wardrobe textures by administrator tags with all-match semantics", async () => {
		await renderPage();
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([
				texture({
					id: 13,
					name: "Tagged Skin",
					tags: textureTags(),
					url: "/textures/tagged.png",
				}),
			]),
		);

		fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
		expect(
			screen.getByTestId("wardrobe-tag-filter-popover"),
		).toBeInTheDocument();
		await waitFor(() => {
			expect(
				screen.getByRole("checkbox", { name: /Featured/ }),
			).toBeInTheDocument();
		});
		fireEvent.click(screen.getByRole("checkbox", { name: /Featured/ }));
		fireEvent.click(screen.getByRole("checkbox", { name: /Classic/ }));

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{
					...wardrobeQuery({ tag_ids: [3, 4], tag_search_method: "all" }),
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(screen.getAllByText("Tagged Skin").length).toBeGreaterThan(0);
		});
		expect(screen.getByText("wardrobe.tagFilterHint.all")).toBeInTheDocument();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.tagSearchMethod.any" }),
		);
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{
					...wardrobeQuery({ tag_ids: [3, 4], tag_search_method: "any" }),
				},
				expect.any(AbortSignal),
			);
		});
	});

	it("closes the tag filter popover on outside click or Escape and debounces tag search", async () => {
		yggdrasilServiceMock.listTextureLibraryTagsPage
			.mockResolvedValueOnce(tagPage(manyTextureTags()))
			.mockResolvedValueOnce(tagPage([rareTextureTag()], 1));
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
		expect(
			screen.getByTestId("wardrobe-tag-filter-popover"),
		).toBeInTheDocument();
		expect(
			screen.queryByText(/wardrobe\.tagSearchMore/),
		).not.toBeInTheDocument();
		const popover = screen.getByTestId("wardrobe-tag-filter-popover");
		await waitFor(() => {
			expect(within(popover).getByText("Rare Nether")).toBeInTheDocument();
		});

		fireEvent.change(
			within(popover).getByPlaceholderText("wardrobe.tagSearchPlaceholder"),
			{
				target: { value: "rare" },
			},
		);
		expect(within(popover).getByText("Rare Nether")).toBeInTheDocument();

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listTextureLibraryTagsPage,
			).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					after_name: undefined,
					after_sort_order: undefined,
					limit: 30,
					keyword: "rare",
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(within(popover).getByText("Rare Nether")).toBeInTheDocument();
			expect(screen.queryByText("Classic 1")).not.toBeInTheDocument();
		});

		// Base UI 等退场动画帧完成才卸载浮层，关闭断言需要异步等待
		fireEvent.keyDown(document, { key: "Escape" });
		await waitFor(() => {
			expect(
				screen.queryByTestId("wardrobe-tag-filter-popover"),
			).not.toBeInTheDocument();
		});

		fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
		expect(
			screen.getByTestId("wardrobe-tag-filter-popover"),
		).toBeInTheDocument();
		fireEvent.click(document.body);
		await waitFor(() => {
			expect(
				screen.queryByTestId("wardrobe-tag-filter-popover"),
			).not.toBeInTheDocument();
		});
	});

	it("shows an empty tag picker when admins have not created tags", async () => {
		yggdrasilServiceMock.listTextureLibraryTagsPage.mockResolvedValue(
			tagPage([]),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listTextureLibraryTagsPage,
			).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					after_name: undefined,
					after_sort_order: undefined,
					limit: 30,
					keyword: undefined,
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(
				within(topDialog()).getByText("wardrobe.noAvailableTags"),
			).toBeInTheDocument();
		});
	});

	it("searches edit tags with paged server results", async () => {
		yggdrasilServiceMock.listTextureLibraryTagsPage
			.mockResolvedValueOnce(tagPage(manyTextureTags(), 25))
			.mockResolvedValueOnce(tagPage([rareTextureTag()], 1))
			.mockResolvedValueOnce(tagPage([], 0));
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);
		const dialog = topDialog();
		await waitFor(() => {
			expect(within(dialog).getByText("Rare Nether")).toBeInTheDocument();
		});
		expect(
			within(dialog).getByPlaceholderText("wardrobe.tagSearchPlaceholder"),
		).toBeInTheDocument();
		expect(
			within(dialog).queryByText(/wardrobe\.tagSearchMore/),
		).not.toBeInTheDocument();

		fireEvent.change(
			within(dialog).getByPlaceholderText("wardrobe.tagSearchPlaceholder"),
			{ target: { value: "rare" } },
		);

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listTextureLibraryTagsPage,
			).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					after_name: undefined,
					after_sort_order: undefined,
					limit: 30,
					keyword: "rare",
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(within(dialog).getByText("Rare Nether")).toBeInTheDocument();
			expect(within(dialog).queryByText("Classic 1")).not.toBeInTheDocument();
		});

		fireEvent.change(
			within(dialog).getByPlaceholderText("wardrobe.tagSearchPlaceholder"),
			{ target: { value: "missing" } },
		);
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listTextureLibraryTagsPage,
			).toHaveBeenLastCalledWith(
				{
					after_id: undefined,
					after_name: undefined,
					after_sort_order: undefined,
					limit: 30,
					keyword: "missing",
				},
				expect.any(AbortSignal),
			);
		});
		await waitFor(() => {
			expect(within(dialog).queryByText("Rare Nether")).not.toBeInTheDocument();
			expect(within(dialog).queryByText("Classic 1")).not.toBeInTheDocument();
			expect(
				within(dialog).getByText("wardrobe.noTagSearchResults"),
			).toBeInTheDocument();
		});
	});

	it("validates uploaded files before calling the wardrobe upload API", async () => {
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile(63, 64, "bad-skin.png")] },
		});

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				expect.stringContaining("profiles.textureUploadInvalidDimensions"),
			);
		});
		expect(yggdrasilServiceMock.uploadWardrobeTexture).not.toHaveBeenCalled();

		const validFile = pngFile();
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [validFile] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file: validFile,
				model: "default",
				name: "",
				textureType: "skin",
			});
		});
	});

	it("auto-detects a cape upload and switches the upload type", async () => {
		detectTextureMock.mockResolvedValue({
			model: null,
			textureType: "cape",
		});
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		const capeFile = pngFile(64, 32, "cape.png");
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [capeFile] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file: capeFile,
				model: "default",
				name: "",
				textureType: "cape",
			});
		});
	});

	it("keeps the selected file and name when switching upload type manually", async () => {
		detectTextureMock.mockResolvedValue({
			model: "default",
			textureType: "skin",
		});
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		const selectedFile = pngFile(64, 32, "cape-override.png");
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [selectedFile] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.change(
			within(dialog).getByPlaceholderText(
				"wardrobe.textureNamePlaceholderFallback",
			),
			{ target: { value: "My Cape" } },
		);

		fireEvent.click(
			within(dialog).getByRole("radio", { name: "home.textureTypeCape" }),
		);
		expect(
			within(dialog).getByText("profiles.selectedFileLabel"),
		).toBeInTheDocument();
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith({
				file: selectedFile,
				model: "default",
				name: "My Cape",
				textureType: "cape",
			});
		});
	});

	it("uploads an optional texture name and shows backend fallback names", async () => {
		await renderPage();

		expect(screen.getAllByText("skin-texture-has").length).toBeGreaterThan(0);
		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile()] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.change(within(dialog).getByLabelText("wardrobe.textureName"), {
			target: { value: "  Blue Jacket  " },
		});
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith(
				expect.objectContaining({
					name: "  Blue Jacket  ",
				}),
			);
		});
	});

	it("passes blank upload names through as optional input and keeps backend fallback labels", async () => {
		const uploaded = texture({
			display_name: null,
			hash: "blank-upload-hash-0001",
			id: 10,
			name: "blank-upload-has",
			url: "/textures/blank-upload.png",
		});
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValueOnce(uploaded);
		yggdrasilServiceMock.listWardrobeTextures
			.mockResolvedValueOnce(wardrobePage([texture()]))
			.mockResolvedValueOnce(wardrobePage([uploaded]));
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile()] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.change(within(dialog).getByLabelText("wardrobe.textureName"), {
			target: { value: "   " },
		});
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith(
				expect.objectContaining({
					name: "   ",
				}),
			);
		});
		await waitFor(() => {
			expect(screen.getAllByText("blank-upload-has").length).toBeGreaterThan(0);
		});
	});

	it("shows an uploaded texture once when the reloaded page already contains it", async () => {
		const uploaded = texture({
			display_name: null,
			hash: "fresh-upload-hash",
			id: 11,
			name: "fresh-upload-skin",
			url: "/textures/fresh-upload.png",
		});
		yggdrasilServiceMock.uploadWardrobeTexture.mockResolvedValueOnce(uploaded);
		yggdrasilServiceMock.listWardrobeTextures
			.mockResolvedValueOnce(wardrobePage([texture()]))
			.mockResolvedValueOnce(wardrobePage([uploaded, texture()], 2));
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile()] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.listWardrobeTextures).toHaveBeenCalledTimes(
				2,
			);
		});
		await waitFor(() => {
			expect(
				screen.getAllByRole("button", { name: /fresh-upload-skin/ }),
			).toHaveLength(1);
		});
		expect(
			screen.getByText(
				'admin.pagination.entriesPage {"current":1,"pages":1,"total":2}',
			),
		).toBeInTheDocument();
	});

	it("reloads the visible tab when it changed while the upload was pending", async () => {
		const oldCape = texture({
			hash: "old-cape-hash",
			id: 20,
			name: "old-cape",
			texture_type: "cape",
			url: "/textures/old-cape.png",
		});
		const uploadedCape = texture({
			display_name: null,
			hash: "pending-cape-hash",
			id: 21,
			name: "pending-cape",
			texture_type: "cape",
			url: "/textures/pending-cape.png",
		});
		let resolveUpload:
			| ((value: MinecraftWardrobeTextureMetadata) => void)
			| null = null;
		yggdrasilServiceMock.uploadWardrobeTexture.mockReturnValueOnce(
			new Promise<MinecraftWardrobeTextureMetadata>((resolve) => {
				resolveUpload = resolve;
			}),
		);
		let capeCalls = 0;
		yggdrasilServiceMock.listWardrobeTextures.mockImplementation(
			async (query: { texture_type?: string }) => {
				if (query.texture_type !== "cape") return wardrobePage([texture()]);
				capeCalls += 1;
				return capeCalls === 1
					? wardrobePage([oldCape])
					: wardrobePage([uploadedCape]);
			},
		);
		await renderPage();

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("radio", { name: "home.textureTypeCape" }),
		);
		fireEvent.change(within(dialog).getByLabelText("profiles.file"), {
			target: { files: [pngFile(64, 32, "cape.png")] },
		});
		await within(dialog).findAllByText("profiles.selectedFileLabel");
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.upload" }),
		);
		await waitFor(() => {
			expect(yggdrasilServiceMock.uploadWardrobeTexture).toHaveBeenCalledWith(
				expect.objectContaining({ textureType: "cape" }),
			);
		});

		// The user can dismiss the dialog while the upload is still running.
		fireEvent.keyDown(document, { key: "Escape" });
		await selectWardrobeType("cape");
		await waitFor(() => {
			expect(capeCalls).toBe(1);
		});

		await act(async () => {
			resolveUpload?.(uploadedCape);
		});

		await waitFor(() => {
			expect(capeCalls).toBe(2);
		});
		await waitFor(() => {
			expect(
				screen.getAllByRole("button", { name: /pending-cape/ }),
			).toHaveLength(1);
		});
	});

	it("edits wardrobe texture name and skin model through the metadata dialog", async () => {
		yggdrasilServiceMock.updateWardrobeTexture.mockResolvedValueOnce(
			texture({
				display_name: "Edited Skin",
				id: 7,
				name: "Edited Skin",
				texture_model: "slim",
			}),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("wardrobe.textureName"), {
			target: { value: "Edited Skin" },
		});
		fireEvent.click(
			within(dialog).getByRole("radio", { name: "profiles.slimModel" }),
		);
		await waitFor(() => {
			expect(
				within(dialog).getByRole("checkbox", { name: /Featured/ }),
			).toBeInTheDocument();
		});
		fireEvent.click(within(dialog).getByRole("checkbox", { name: /Featured/ }));
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.save" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.updateWardrobeTexture).toHaveBeenCalledWith(
				7,
				{
					display_name: "Edited Skin",
					texture_model: "slim",
				},
			);
		});
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.replaceWardrobeTextureTags,
			).toHaveBeenCalledWith(7, {
				tag_ids: [3],
			});
		});
		await waitFor(() => {
			expect(screen.getAllByText("Edited Skin").length).toBeGreaterThan(0);
		});
	});

	it("clears blank edited texture names so the backend fallback is used", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([
				texture({
					display_name: "Custom Skin",
					name: "Custom Skin",
				}),
			]),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("wardrobe.textureName"), {
			target: { value: "   " },
		});
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.save" }),
		);

		await waitFor(() => {
			expect(yggdrasilServiceMock.updateWardrobeTexture).toHaveBeenCalledWith(
				7,
				{
					display_name: null,
					texture_model: "default",
				},
			);
		});
	});

	it("does not repeatedly load edit tags after the tag request fails", async () => {
		yggdrasilServiceMock.listTextureLibraryTagsPage.mockRejectedValue(
			new Error("tags offline"),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("tags offline");
		});
		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listTextureLibraryTagsPage,
			).toHaveBeenCalledTimes(1);
		});
	});

	it("keeps the edit dialog open and does not replace local texture data when saving fails", async () => {
		yggdrasilServiceMock.updateWardrobeTexture.mockRejectedValueOnce(
			new Error("save failed"),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);
		const dialog = topDialog();
		fireEvent.change(within(dialog).getByLabelText("wardrobe.textureName"), {
			target: { value: "Broken Save" },
		});
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.save" }),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("save failed");
		});
		expect(
			within(topDialog()).getByText("wardrobe.editDialogTitle"),
		).toBeInTheDocument();
		expect(screen.queryByText("Broken Save")).not.toBeInTheDocument();
		expect(screen.getAllByText("skin-texture-has").length).toBeGreaterThan(0);
	});

	it("keeps the edit dialog open when tag replacement fails after metadata saves", async () => {
		yggdrasilServiceMock.replaceWardrobeTextureTags.mockRejectedValueOnce(
			new Error("tag save failed"),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.editAction" }),
		);
		const dialog = topDialog();
		await waitFor(() => {
			expect(
				within(dialog).getByRole("checkbox", { name: /Featured/ }),
			).toBeInTheDocument();
		});
		fireEvent.click(within(dialog).getByRole("checkbox", { name: /Featured/ }));
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.save" }),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("tag save failed");
		});
		expect(
			within(topDialog()).getByText("wardrobe.editDialogTitle"),
		).toBeInTheDocument();
		// The metadata write was accepted by the server, so the new name shows
		// locally at once (card + preview) even though the tag write failed.
		expect(screen.getAllByText("Edited Skin").length).toBeGreaterThan(0);
		expect(screen.queryByText("skin-texture-has")).not.toBeInTheDocument();
	});

	it("submits a public wardrobe texture for library review and updates progress", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([
				texture({
					library_status: "private",
				}),
			]),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", {
				name: "wardrobe.librarySubmitReviewAction",
			}),
		);

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.submitTextureLibraryReview,
			).toHaveBeenCalledWith(7);
		});
		await waitFor(() => {
			expect(
				screen.getAllByText("wardrobe.libraryStatus.pending_review").length,
			).toBeGreaterThan(0);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"wardrobe.librarySubmitSuccessPending",
		);
	});

	it("withdraws a pending texture library submission from the wardrobe", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([
				texture({
					library_status: "pending_review",
				}),
			]),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", {
				name: "wardrobe.libraryWithdrawAction",
			}),
		);

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.withdrawTextureLibrarySubmission,
			).toHaveBeenCalledWith(7);
		});
		await waitFor(() => {
			const card = screen.getByTestId("wardrobe-texture-card-7");
			expect(
				within(card).queryByText("wardrobe.libraryStatus.private"),
			).not.toBeInTheDocument();
			expect(within(card).queryByText("64x64")).not.toBeInTheDocument();
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"wardrobe.libraryWithdrawSuccess",
		);
	});

	it("lets users choose 10 or 20 textures per page", async () => {
		yggdrasilServiceMock.listWardrobeTextures.mockReset();
		yggdrasilServiceMock.listWardrobeTextures.mockResolvedValue(
			wardrobePage([texture()], 21),
		);
		await renderPage();

		fireEvent.click(
			screen.getByRole("combobox", { name: "admin.pagination.pageSize" }),
		);
		expect(
			await screen.findByRole("option", {
				name: 'admin.pagination.pageSizeOption {"count":10}',
			}),
		).toBeInTheDocument();
		const option20 = screen.getByRole("option", {
			name: 'admin.pagination.pageSizeOption {"count":20}',
		});
		fireEvent.pointerDown(option20);
		fireEvent.click(option20);

		await waitFor(() => {
			expect(
				yggdrasilServiceMock.listWardrobeTextures,
			).toHaveBeenLastCalledWith(
				{ ...wardrobeQuery({ limit: 20 }) },
				expect.any(AbortSignal),
			);
		});
	});

	it("shows the profile skin avatar without exposing UUIDs in the bind dialog", async () => {
		yggdrasilServiceMock.listProfileTextures.mockResolvedValue([
			{
				...texture({ texture_type: "skin", url: "/textures/profile-skin.png" }),
				source: "bound",
			},
		]);
		await renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.bindToProfile" }),
		);
		const dialog = topDialog();

		await waitFor(() => {
			expect(within(dialog).getByText("ProfileOne")).toBeInTheDocument();
			expect(
				within(dialog).getByTestId("wardrobe-bind-avatar-image-profile-one"),
			).toHaveAttribute("src", "/textures/profile-skin.png");
		});
		expect(within(dialog).queryByText("profile-one")).not.toBeInTheDocument();
	});

	it("opens bind, edit and delete actions from a texture card context menu", async () => {
		await renderPage();

		fireEvent.contextMenu(screen.getByTestId("wardrobe-texture-card-7"));
		expect(
			await screen.findByTestId("wardrobe-context-bind-7"),
		).toBeInTheDocument();
		expect(screen.getByTestId("wardrobe-context-edit-7")).toBeInTheDocument();
		fireEvent.click(screen.getByTestId("wardrobe-context-delete-7"));

		const dialog = topDialog();
		expect(
			within(dialog).getByText("wardrobe.deleteDialogTitle"),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText(/^wardrobe\.deleteDialogDescription/),
		).toHaveClass("text-destructive");
	});

	it("shows remaining texture quota inside the upload dialog and blocks upload at the limit", async () => {
		useAuthStore.setState({
			user: {
				quotas: {
					max_profiles: 0,
					max_textures: 2,
					used_profiles: 0,
					used_textures: 2,
					remaining_profiles: null,
					remaining_textures: 0,
				},
			} as never,
		});
		await renderPage();

		fireEvent.click(
			screen.getAllByRole("button", { name: "wardrobe.uploadTab" })[0],
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText('wardrobe.quotaReached {"used":2,"max":2}'),
		).toBeInTheDocument();
		expect(
			within(dialog).getByRole("button", { name: "common.upload" }),
		).toBeDisabled();
	});
});
