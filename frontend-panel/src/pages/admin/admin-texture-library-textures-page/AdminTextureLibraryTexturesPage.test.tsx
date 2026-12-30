import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AdminTextureLibraryTexturesPage from "@/pages/admin/admin-texture-library-textures-page/AdminTextureLibraryTexturesPage";
import type { AdminTextureLibraryPage } from "@/types/api";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const adminTextureLibraryServiceMock = vi.hoisted(() => ({
	approveTexture: vi.fn(),
	deleteTexture: vi.fn(),
	getTexture: vi.fn(),
	listTextures: vi.fn(),
	rejectTexture: vi.fn(),
	unpublishTexture: vi.fn(),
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

// Texture avatars fetch their generated preview; the preview URL resolves to
// a blob object URL in tests. The raw texture is shown until it resolves.
let previewObjectUrlCounter = 0;
const previewObjectUrls: string[] = [];
let previewFetchSpy: ReturnType<typeof vi.spyOn> | undefined;
const originalCreateObjectURL = URL.createObjectURL;
const originalRevokeObjectURL = URL.revokeObjectURL;

vi.mock("@/components/yggdrasil/MinecraftPreview", () => ({
	MinecraftPreview: ({
		capeUrl,
		label,
		model,
		playerName,
		skinUrl,
	}: {
		capeUrl?: string | null;
		label: string;
		model?: "default" | "slim";
		playerName?: string | null;
		skinUrl?: string | null;
	}) => (
		<div
			data-testid="minecraft-preview"
			data-cape-url={capeUrl ?? ""}
			data-model={model ?? ""}
			data-player-name={playerName ?? ""}
			data-skin-url={skinUrl ?? ""}
		>
			{label}
		</div>
	),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminTextureLibraryService: adminTextureLibraryServiceMock,
	};
});

vi.mock("@/hooks/useApiError", () => ({
	handleApiError: (error: unknown) => {
		toastMock.error(error instanceof Error ? error.message : String(error));
	},
}));

function texturePage(
	items: AdminTextureLibraryPage["items"] = [texture()],
): AdminTextureLibraryPage {
	return {
		items,
		limit: 20,
		total: items.length,
	};
}

function texture(
	overrides: Partial<AdminTextureLibraryPage["items"][number]> = {},
): AdminTextureLibraryPage["items"][number] {
	return {
		created_at: "2026-06-15T00:00:00Z",
		display_name: "Review Skin",
		file_size: 128,
		hash: "hash-review",
		height: 64,
		id: 12,
		library_review_note: null,
		library_reviewed_at: "2026-06-15T01:00:00Z",
		library_round_id: 34,
		library_status: "pending_review",
		library_submitted_at: "2026-06-15T00:30:00Z",
		mime_type: "image/png",
		name: "Review Skin",
		preview_url: "/textures/hash-review-preview.png",
		tags: [],
		texture_model: "slim",
		texture_type: "skin",
		updated_at: "2026-06-15T00:00:00Z",
		uploader: {
			avatar: {
				source: "upload",
				url_1024: "/admin/avatars/users/1/1024?v=2",
				url_512: "/admin/avatars/users/1/512?v=2",
				version: 2,
			},
			id: 1,
			name: "Steve",
			public_uuid: "user-public-uuid",
			username: "steve",
		},
		url: "/textures/hash-review.png",
		width: 64,
		...overrides,
	};
}

function LocationProbe() {
	const location = useLocation();
	return (
		<div
			data-testid="current-path"
			data-location={`${location.pathname}${location.search}`}
		>
			{location.pathname}
		</div>
	);
}

function renderPage(mode: "all" | "reviews" = "reviews") {
	render(
		<MemoryRouter>
			<AdminTextureLibraryTexturesPage mode={mode} />
		</MemoryRouter>,
	);
}

function renderListRoute(mode: "all" | "reviews" = "reviews") {
	render(
		<MemoryRouter initialEntries={["/app/admin/texture-library"]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/admin/texture-library"
					element={<AdminTextureLibraryTexturesPage mode={mode} />}
				/>
				<Route
					path="/app/admin/texture-library/:textureId"
					element={<div data-testid="texture-detail-route" />}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

function renderDetailRoute(
	textureId = "12",
	initialEntry:
		| string
		| {
				pathname: string;
				state?: Record<string, unknown>;
		  } = `/app/admin/texture-library/${textureId}`,
) {
	render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/admin/texture-library"
					element={<AdminTextureLibraryTexturesPage mode="all" />}
				/>
				<Route
					path="/app/admin/texture-library/reviews"
					element={<div data-testid="reviews-route" />}
				/>
				<Route
					path="/app/admin/texture-library/:textureId"
					element={<AdminTextureLibraryTexturesPage mode="detail" />}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

function visibleDialogs() {
	return screen
		.queryAllByRole("dialog", { hidden: true })
		.filter((element) => !element.hasAttribute("hidden"));
}

function topDialog() {
	const dialog = visibleDialogs().at(-1);
	expect(dialog).toBeDefined();
	return dialog as HTMLElement;
}

afterEach(() => {
	previewFetchSpy?.mockRestore();
	URL.createObjectURL = originalCreateObjectURL;
	URL.revokeObjectURL = originalRevokeObjectURL;
});

beforeEach(() => {
	previewObjectUrls.length = 0;
	// Patch the static methods only: replacing the URL constructor entirely
	// breaks router code that calls `new URL(...)`.
	URL.createObjectURL = vi.fn(() => {
		previewObjectUrlCounter += 1;
		const url = `blob:preview-${previewObjectUrlCounter}`;
		previewObjectUrls.push(url);
		return url;
	});
	URL.revokeObjectURL = vi.fn();
	previewFetchSpy = vi.spyOn(globalThis, "fetch").mockResolvedValue({
		ok: true,
		status: 200,
		blob: async () => new Blob(["png-bytes"], { type: "image/png" }),
	} as Response);
});

describe("AdminTextureLibraryTexturesPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage(),
		);
		adminTextureLibraryServiceMock.approveTexture.mockResolvedValue(
			texture({ library_status: "published" }),
		);
		adminTextureLibraryServiceMock.rejectTexture.mockResolvedValue(
			texture({
				library_review_note: "not acceptable",
				library_status: "rejected",
			}),
		);
		adminTextureLibraryServiceMock.deleteTexture.mockResolvedValue(undefined);
		adminTextureLibraryServiceMock.unpublishTexture.mockResolvedValue(
			texture({ library_status: "private" }),
		);
	});

	it("loads the review queue with pending public unpublished filters", async () => {
		renderPage("reviews");

		await screen.findByText("Review Skin");

		expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledWith(
			{
				after_id: undefined,
				after_updated_at: undefined,
				keyword: undefined,
				library_status: "pending_review",
				limit: 20,
				published: false,
				texture_type: undefined,
			},
			expect.any(AbortSignal),
		);
		expect(
			screen.getByText(
				"admin.textureLibraryTexturesPage.libraryStatus.pending_review",
			),
		).toBeInTheDocument();
	});

	it("uses the shared texture avatar preview rules in the texture table", async () => {
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage([
				texture({
					display_name: "Review Skin",
					id: 12,
					name: "Review Skin",
					preview_url: "/textures/hash-review-preview.png",
					texture_type: "skin",
					url: "/textures/hash-review.png",
				}),
				texture({
					display_name: "Review Cape",
					id: 13,
					name: "Review Cape",
					preview_url: "/textures/cape-preview.png",
					texture_model: "default",
					texture_type: "cape",
					url: "/textures/cape.png",
				}),
			]),
		);

		renderPage("reviews");
		await screen.findByText("Review Cape");

		expect(screen.getByTestId("admin-texture-preview-12")).toHaveAttribute(
			"title",
			"Review Skin",
		);
		expect(
			screen.getByTestId("admin-texture-preview-image-12"),
		).toHaveAttribute("src", "/textures/hash-review.png");
		expect(screen.getByTestId("admin-texture-preview-13")).toHaveAttribute(
			"title",
			"Review Cape",
		);
		const capeImage = await screen.findByTestId(
			"admin-texture-preview-image-13",
		);
		expect(capeImage).toHaveAttribute("src", "/textures/cape.png");
		expect(capeImage).toHaveClass("h-[200%]", "w-[640%]");
		expect(capeImage.parentElement).toHaveAttribute(
			"data-slot",
			"minecraft-cape-face",
		);
		expect(
			document.querySelector(
				'img[src="/api/v1/admin/avatars/users/1/512?v=2"]',
			),
		).toBeInTheDocument();
		expect(screen.getAllByText("@steve · #1")).not.toHaveLength(0);
	});

	it("opens the texture detail route when a texture row is clicked", async () => {
		renderListRoute("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(screen.getByText("Review Skin").closest("tr") as Element);

		expect(screen.getByTestId("current-path")).toHaveTextContent(
			"/app/admin/texture-library/12",
		);
		expect(screen.getByTestId("texture-detail-route")).toBeInTheDocument();
	});

	it("does not navigate when a review action button is clicked", async () => {
		renderListRoute("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);

		expect(screen.getByTestId("current-path")).toHaveTextContent(
			"/app/admin/texture-library",
		);
		expect(
			screen.queryByTestId("texture-detail-route"),
		).not.toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.rejectTitle"),
		).toBeInTheDocument();
	});

	it("confirms and deletes a texture from the table without navigating", async () => {
		renderListRoute("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "common.delete",
			}),
		);

		expect(screen.getByTestId("current-path")).toHaveTextContent(
			"/app/admin/texture-library",
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText("admin.textureLibraryTexturesPage.deleteTitle"),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText(
				'admin.textureLibraryTexturesPage.deleteDescription {"name":"Review Skin"}',
			),
		).toBeInTheDocument();

		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.delete" }),
		);

		await screen.findByText("Review Skin");
		expect(adminTextureLibraryServiceMock.deleteTexture).toHaveBeenCalledWith(
			12,
		);
		expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledTimes(
			2,
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryTexturesPage.deleteSuccess",
		);
		expect(screen.getByTestId("current-path")).toHaveTextContent(
			"/app/admin/texture-library",
		);
	});

	it("loads a texture detail with the shared page module", async () => {
		adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
			texture({
				display_name: "Detail Skin",
				file_size: 1536,
				tags: [
					{
						color: "#6ee7b7",
						created_at: "2026-06-15T00:00:00Z",
						id: 7,
						name: "Featured",
						sort_order: 0,
						updated_at: "2026-06-15T00:00:00Z",
					},
				],
			}),
		);

		renderDetailRoute("12");

		await screen.findByRole("heading", { level: 1, name: "Detail Skin" });
		expect(adminTextureLibraryServiceMock.getTexture).toHaveBeenCalledWith(
			12,
			expect.any(AbortSignal),
		);
		expect(adminTextureLibraryServiceMock.listTextures).not.toHaveBeenCalled();
		expect(screen.getByText("1.5 KiB")).toBeInTheDocument();
		expect(screen.getAllByText("Detail Skin")).toHaveLength(1);
		expect(await screen.findByTestId("minecraft-preview")).toBeInTheDocument();
		expect(
			document.querySelector(
				'img[src="/api/v1/admin/avatars/users/1/512?v=2"]',
			),
		).toBeInTheDocument();
		expect(screen.getByText("Steve")).toBeInTheDocument();
		expect(screen.getByText("@steve · #1")).toBeInTheDocument();
		expect(screen.getByText("Featured")).toBeInTheDocument();
	});

	it("returns from texture detail to the previous list route and query", async () => {
		adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
			texture({ display_name: "Detail Skin" }),
		);
		renderDetailRoute("12", {
			pathname: "/app/admin/texture-library/12",
			state: {
				returnTo: "/app/admin/texture-library/reviews?keyword=Detail",
			},
		});

		await screen.findByRole("heading", { level: 1, name: "Detail Skin" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryDetailPage.backToPrevious",
			}),
		);

		expect(await screen.findByTestId("reviews-route")).toBeInTheDocument();
		expect(screen.getByTestId("current-path")).toHaveAttribute(
			"data-location",
			"/app/admin/texture-library/reviews?keyword=Detail",
		);
	});

	it("deletes a texture from the detail page and returns to the texture list", async () => {
		adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
			texture({ display_name: "Detail Skin" }),
		);

		renderDetailRoute("12");

		await screen.findByRole("heading", { level: 1, name: "Detail Skin" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "common.delete",
			}),
		);
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.delete" }),
		);

		expect(adminTextureLibraryServiceMock.deleteTexture).toHaveBeenCalledWith(
			12,
		);
		expect(
			await screen.findByText("admin.textureLibraryTexturesPage.title"),
		).toBeInTheDocument();
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryTexturesPage.deleteSuccess",
		);
	});

	it("requires a review note before rejecting a pending texture", async () => {
		renderPage("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);

		expect(toastMock.error).toHaveBeenCalledWith(
			"admin.textureLibraryTexturesPage.reviewNoteRequired",
		);
		expect(adminTextureLibraryServiceMock.rejectTexture).not.toHaveBeenCalled();
	});

	it("approves a texture through its library round id", async () => {
		renderPage("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		);
		fireEvent.click(
			within(topDialog()).getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		);

		await waitFor(() => {
			expect(
				adminTextureLibraryServiceMock.approveTexture,
			).toHaveBeenCalledWith(34, { review_note: null });
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryTexturesPage.approveSuccess",
		);
	});

	it("rejects a texture through its library round id", async () => {
		renderPage("reviews");
		await screen.findByText("Review Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);
		const dialog = topDialog();
		fireEvent.change(
			within(dialog).getByLabelText(
				"admin.textureLibraryTexturesPage.reviewNote",
			),
			{ target: { value: "bad dimensions" } },
		);
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);

		await waitFor(() => {
			expect(adminTextureLibraryServiceMock.rejectTexture).toHaveBeenCalledWith(
				34,
				{ review_note: "bad dimensions" },
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryTexturesPage.rejectSuccess",
		);
	});

	it("does not retarget an open review when a reload replaces the round", async () => {
		renderPage("reviews");
		await screen.findByText("Review Skin");
		const refresh = screen.getByText("common.refresh").closest("button");
		if (!refresh) throw new Error("Refresh button was not rendered");
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		);
		expect(
			within(topDialog()).queryByText(
				"admin.textureLibraryTexturesPage.reviewOutdated",
			),
		).not.toBeInTheDocument();
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage([texture({ library_round_id: 99 })]),
		);
		fireEvent.click(refresh);
		await waitFor(() =>
			expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledTimes(
				2,
			),
		);
		await waitFor(() =>
			expect(
				within(topDialog()).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.approveAction",
				}),
			).toBeDisabled(),
		);
		// The disabled submit must explain itself: the dialog still targets the
		// round it was opened for, which is no longer the texture's current one.
		expect(within(topDialog()).getByRole("alert")).toHaveTextContent(
			"admin.textureLibraryTexturesPage.reviewOutdated",
		);
		expect(
			within(topDialog()).getByRole("button", { name: "common.cancel" }),
		).toBeEnabled();
		fireEvent.click(
			within(topDialog()).getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		);
		expect(
			adminTextureLibraryServiceMock.approveTexture,
		).not.toHaveBeenCalled();
	});

	it("discards an open review when its texture leaves the page data", async () => {
		renderPage("reviews");
		await screen.findByText("Review Skin");
		const refresh = screen.getByText("common.refresh").closest("button");
		if (!refresh) throw new Error("Refresh button was not rendered");
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);
		fireEvent.change(
			within(topDialog()).getByLabelText(
				"admin.textureLibraryTexturesPage.reviewNote",
			),
			{ target: { value: "stale note" } },
		);

		// The texture drops out of the reloaded page...
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage([]),
		);
		fireEvent.click(refresh);
		await waitFor(() =>
			expect(screen.queryByText("Review Skin")).not.toBeInTheDocument(),
		);
		await waitFor(() => expect(visibleDialogs()).toHaveLength(0));

		// ...and comes back on the next reload: the old target must not revive.
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage(),
		);
		fireEvent.click(refresh);
		await screen.findByText("Review Skin");
		expect(visibleDialogs()).toHaveLength(0);

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);
		expect(
			within(topDialog()).getByLabelText(
				"admin.textureLibraryTexturesPage.reviewNote",
			),
		).toHaveValue("");
	});

	it("disables review actions for textures without a library round", async () => {
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage([texture({ library_round_id: null })]),
		);

		renderPage("reviews");
		await screen.findByText("Review Skin");

		expect(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		).toBeDisabled();
		expect(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		).toBeDisabled();
		expect(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.unpublishAction",
			}),
		).toBeDisabled();
		expect(screen.getByRole("button", { name: "common.delete" })).toBeEnabled();
	});
});
