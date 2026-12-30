import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import {
	MemoryRouter,
	Route,
	Routes,
	useLocation,
	useNavigate,
} from "react-router-dom";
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

vi.mock("@/components/yggdrasil/MinecraftPreview", () => ({
	MinecraftPreview: ({ label }: { label: string }) => (
		<div data-testid="minecraft-preview">{label}</div>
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
	getApiErrorMessage: (error: unknown) =>
		error instanceof Error ? error.message : String(error),
	handleApiError: (error: unknown) => {
		toastMock.error(error instanceof Error ? error.message : String(error));
	},
}));

let previewObjectUrlCounter = 0;
const originalCreateObjectURL = URL.createObjectURL;
const originalRevokeObjectURL = URL.revokeObjectURL;
let previewFetchSpy: ReturnType<typeof vi.spyOn> | undefined;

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
				source: "none",
				url_1024: null,
				url_512: null,
				version: 0,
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

function DetailNavProbe() {
	const navigate = useNavigate();
	return (
		<button
			type="button"
			onClick={() => navigate("/app/admin/texture-library/13")}
		>
			go to 13
		</button>
	);
}

function renderListPage(mode: "all" | "reviews" = "all") {
	const view = render(
		<MemoryRouter initialEntries={["/app/admin/texture-library"]}>
			<Routes>
				<Route
					path="/app/admin/texture-library"
					element={<AdminTextureLibraryTexturesPage mode={mode} />}
				/>
			</Routes>
		</MemoryRouter>,
	);
	return view;
}

function renderDetailPage(textureId = "12") {
	const view = render(
		<MemoryRouter initialEntries={[`/app/admin/texture-library/${textureId}`]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/admin/texture-library"
					element={<div data-testid="library-route" />}
				/>
				<Route
					path="/app/admin/texture-library/:textureId"
					element={<AdminTextureLibraryTexturesPage mode="detail" />}
				/>
			</Routes>
		</MemoryRouter>,
	);
	return view;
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

async function chooseOption(
	comboboxName: string,
	optionName: string,
): Promise<void> {
	fireEvent.click(screen.getByRole("combobox", { name: comboboxName }));
	const option = await screen.findByRole("option", { name: optionName });
	fireEvent.pointerDown(option);
	fireEvent.click(option);
}

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (reason?: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, reject, resolve };
}

afterEach(() => {
	previewFetchSpy?.mockRestore();
	URL.createObjectURL = originalCreateObjectURL;
	URL.revokeObjectURL = originalRevokeObjectURL;
});

beforeEach(() => {
	previewObjectUrlCounter = 0;
	URL.createObjectURL = vi.fn(() => {
		previewObjectUrlCounter += 1;
		return `blob:preview-${previewObjectUrlCounter}`;
	});
	URL.revokeObjectURL = vi.fn();
	previewFetchSpy = vi.spyOn(globalThis, "fetch").mockResolvedValue({
		ok: true,
		status: 200,
		blob: async () => new Blob(["png-bytes"], { type: "image/png" }),
	} as Response);
});

describe("AdminTextureLibraryTexturesPage edge flows", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
			texturePage(),
		);
		adminTextureLibraryServiceMock.approveTexture.mockResolvedValue(
			texture({ library_status: "published" }),
		);
		adminTextureLibraryServiceMock.rejectTexture.mockResolvedValue(
			texture({ library_status: "rejected" }),
		);
		adminTextureLibraryServiceMock.unpublishTexture.mockResolvedValue(
			texture({ library_status: "private" }),
		);
		adminTextureLibraryServiceMock.deleteTexture.mockResolvedValue(undefined);
	});

	describe("list mode", () => {
		it("loads all textures without filters and renders the empty state", async () => {
			adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
				texturePage([]),
			);

			renderListPage("all");

			expect(
				await screen.findByText("admin.textureLibraryTexturesPage.emptyTitle"),
			).toBeInTheDocument();
			expect(
				screen.getByText("admin.textureLibraryTexturesPage.emptyDescription"),
			).toBeInTheDocument();
			expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledWith(
				{
					after_id: undefined,
					after_updated_at: undefined,
					keyword: undefined,
					library_status: undefined,
					limit: 20,
					published: undefined,
					texture_type: undefined,
				},
				expect.any(AbortSignal),
			);
		});

		it("surfaces list load errors and reloads through the refresh button", async () => {
			adminTextureLibraryServiceMock.listTextures.mockRejectedValueOnce(
				new Error("list denied"),
			);

			renderListPage("all");

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("list denied");
			});
			expect(
				await screen.findByText("admin.textureLibraryTexturesPage.emptyTitle"),
			).toBeInTheDocument();

			adminTextureLibraryServiceMock.listTextures.mockResolvedValueOnce(
				texturePage(),
			);
			fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));

			expect(await screen.findByText("Review Skin")).toBeInTheDocument();
			expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledTimes(
				2,
			);
		});

		it("filters by keyword, shows the filtered empty state, and resets filters", async () => {
			renderListPage("all");
			await screen.findByText("Review Skin");

			adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
				texturePage([]),
			);
			const search = screen.getByPlaceholderText(
				"admin.textureLibraryTexturesPage.searchPlaceholder",
			);
			fireEvent.change(search, { target: { value: "cape" } });

			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({ keyword: "cape" }),
					expect.any(AbortSignal),
				);
			});
			expect(
				await screen.findByText(
					"admin.textureLibraryTexturesPage.filteredEmptyTitle",
				),
			).toBeInTheDocument();

			fireEvent.click(
				screen.getByRole("button", { name: /admin\.showFilters/ }),
			);
			fireEvent.click(
				await screen.findByRole("button", { name: "admin.clearFilters" }),
			);

			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({
						keyword: undefined,
						library_status: undefined,
						published: undefined,
						texture_type: undefined,
					}),
					expect.any(AbortSignal),
				);
			});
			expect(search).toHaveValue("");
			expect(
				await screen.findByText("admin.textureLibraryTexturesPage.emptyTitle"),
			).toBeInTheDocument();
		});

		it("applies type, status, publication, and page size filters", async () => {
			renderListPage("all");
			await screen.findByText("Review Skin");

			fireEvent.click(
				screen.getByRole("button", { name: /admin\.showFilters/ }),
			);
			await chooseOption(
				"admin.textureLibraryTexturesPage.typeLabel",
				"wardrobe.type.cape",
			);
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({ texture_type: "cape" }),
					expect.any(AbortSignal),
				);
			});

			await chooseOption(
				"admin.textureLibraryTexturesPage.statusLabel",
				"admin.textureLibraryTexturesPage.libraryStatus.published",
			);
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({
						library_status: "published",
						texture_type: "cape",
					}),
					expect.any(AbortSignal),
				);
			});

			await chooseOption(
				"admin.textureLibraryTexturesPage.publishedLabel",
				"admin.textureLibraryTexturesPage.publishedOnly",
			);
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({
						library_status: "published",
						published: true,
						texture_type: "cape",
					}),
					expect.any(AbortSignal),
				);
			});

			await chooseOption(
				"admin.pagination.pageSize",
				'admin.pagination.pageSizeOption {"count":50}',
			);
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenLastCalledWith(
					expect.objectContaining({ limit: 50 }),
					expect.any(AbortSignal),
				);
			});
		});
	});

	describe("review actions", () => {
		it("keeps the approve dialog open after a failed submission and recovers on retry", async () => {
			adminTextureLibraryServiceMock.approveTexture.mockRejectedValueOnce(
				new Error("approve failed"),
			);
			renderListPage("reviews");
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
				expect(toastMock.error).toHaveBeenCalledWith("approve failed");
			});
			expect(visibleDialogs()).toHaveLength(1);
			expect(
				within(topDialog()).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.approveAction",
				}),
			).toBeEnabled();
			expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledTimes(
				1,
			);

			fireEvent.click(
				within(topDialog()).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.approveAction",
				}),
			);

			await waitFor(() => {
				expect(toastMock.success).toHaveBeenCalledWith(
					"admin.textureLibraryTexturesPage.approveSuccess",
				);
			});
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenCalledTimes(2);
			});
		});

		it("rejects a whitespace-only review note for rejection", async () => {
			renderListPage("reviews");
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
				{ target: { value: "   " } },
			);
			fireEvent.click(
				within(dialog).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.rejectAction",
				}),
			);

			expect(toastMock.error).toHaveBeenCalledWith(
				"admin.textureLibraryTexturesPage.reviewNoteRequired",
			);
			expect(
				adminTextureLibraryServiceMock.rejectTexture,
			).not.toHaveBeenCalled();
		});

		it("unpublishes a published texture through its library round and reloads", async () => {
			adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
				texturePage([
					texture({
						display_name: "Live Skin",
						library_status: "published",
					}),
				]),
			);
			renderListPage("all");
			await screen.findByText("Live Skin");

			fireEvent.click(
				screen.getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			);
			const dialog = topDialog();
			expect(
				within(dialog).getByText(
					"admin.textureLibraryTexturesPage.unpublishTitle",
				),
			).toBeInTheDocument();
			expect(
				within(dialog).getByText(
					'admin.textureLibraryTexturesPage.unpublishDescription {"name":"Live Skin"}',
				),
			).toBeInTheDocument();
			fireEvent.change(
				within(dialog).getByLabelText(
					"admin.textureLibraryTexturesPage.reviewNote",
				),
				{ target: { value: "  removed from library  " } },
			);
			fireEvent.click(
				within(dialog).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			);

			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.unpublishTexture,
				).toHaveBeenCalledWith(34, {
					review_note: "removed from library",
				});
			});
			expect(toastMock.success).toHaveBeenCalledWith(
				"admin.textureLibraryTexturesPage.unpublishSuccess",
			);
			expect(await screen.findByText("Live Skin")).toBeInTheDocument();
			await waitFor(() => {
				expect(
					adminTextureLibraryServiceMock.listTextures,
				).toHaveBeenCalledTimes(2);
			});
		});

		it("prefills the review note from the texture, clears it on cancel, and blocks closing while submitting", async () => {
			adminTextureLibraryServiceMock.listTextures.mockResolvedValue(
				texturePage([
					texture({
						library_review_note: "previous note",
						library_status: "published",
					}),
				]),
			);
			renderListPage("all");
			await screen.findByText("Review Skin");

			fireEvent.click(
				screen.getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			);
			let dialog = topDialog();
			expect(
				within(dialog).getByLabelText(
					"admin.textureLibraryTexturesPage.reviewNote",
				),
			).toHaveValue("previous note");

			fireEvent.click(
				within(dialog).getByRole("button", { name: "common.cancel" }),
			);
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});

			const pending = deferred<ReturnType<typeof texture>>();
			adminTextureLibraryServiceMock.unpublishTexture.mockReturnValueOnce(
				pending.promise,
			);
			fireEvent.click(
				screen.getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			);
			dialog = topDialog();
			// Closing previously cleared the draft, so the dialog reopens fresh.
			expect(
				within(dialog).getByLabelText(
					"admin.textureLibraryTexturesPage.reviewNote",
				),
			).toHaveValue("previous note");

			fireEvent.click(
				within(dialog).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			);
			expect(
				within(topDialog()).getByRole("button", { name: "common.cancel" }),
			).toBeDisabled();
			expect(
				within(topDialog()).getByRole("button", {
					name: "admin.textureLibraryTexturesPage.unpublishAction",
				}),
			).toBeDisabled();

			await act(async () => {
				pending.resolve(texture({ library_status: "private" }));
				await pending.promise;
			});
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});
		});

		it("keeps the delete dialog open after an API error and allows cancelling or retrying", async () => {
			adminTextureLibraryServiceMock.deleteTexture.mockRejectedValueOnce(
				new Error("delete failed"),
			);
			renderListPage("reviews");
			await screen.findByText("Review Skin");

			fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
			fireEvent.click(
				within(topDialog()).getByRole("button", { name: "common.delete" }),
			);

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("delete failed");
			});
			expect(visibleDialogs()).toHaveLength(1);
			expect(adminTextureLibraryServiceMock.listTextures).toHaveBeenCalledTimes(
				1,
			);

			fireEvent.click(
				within(topDialog()).getByRole("button", { name: "common.delete" }),
			);

			await waitFor(() => {
				expect(toastMock.success).toHaveBeenCalledWith(
					"admin.textureLibraryTexturesPage.deleteSuccess",
				);
			});
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});
			expect(
				adminTextureLibraryServiceMock.deleteTexture,
			).toHaveBeenCalledTimes(2);
		});
	});

	describe("detail mode", () => {
		it("renders the invalid id state without fetching any texture", async () => {
			renderDetailPage("not-a-number");

			expect(
				await screen.findByText("admin.textureLibraryDetailPage.invalidId"),
			).toBeInTheDocument();
			expect(
				screen.getByText("admin.textureLibraryDetailPage.title"),
			).toBeInTheDocument();
			expect(adminTextureLibraryServiceMock.getTexture).not.toHaveBeenCalled();
			expect(
				adminTextureLibraryServiceMock.listTextures,
			).not.toHaveBeenCalled();
		});

		it("ignores zero and negative texture ids", async () => {
			const { unmount } = renderDetailPage("0");
			expect(
				await screen.findByText("admin.textureLibraryDetailPage.invalidId"),
			).toBeInTheDocument();
			unmount();

			renderDetailPage("-5");
			expect(
				await screen.findByText("admin.textureLibraryDetailPage.invalidId"),
			).toBeInTheDocument();
			expect(adminTextureLibraryServiceMock.getTexture).not.toHaveBeenCalled();
		});

		it("keeps the detail reveal mounted while refreshing the same texture", async () => {
			const refresh = deferred<ReturnType<typeof texture>>();
			adminTextureLibraryServiceMock.getTexture
				.mockResolvedValueOnce(texture({ display_name: "Detail Skin" }))
				.mockReturnValueOnce(refresh.promise);
			const { container } = renderDetailPage("12");
			expect(
				await screen.findByRole("heading", { level: 1, name: "Detail Skin" }),
			).toBeInTheDocument();
			const aside = container.querySelector("aside");
			expect(aside).toHaveClass("animate-in");

			fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));

			expect(
				screen.getByRole("heading", { level: 1, name: "Detail Skin" }),
			).toBeInTheDocument();
			expect(container.querySelector("aside")).toBe(aside);

			await act(async () => {
				refresh.resolve(texture({ display_name: "Refreshed Skin" }));
				await refresh.promise;
			});
			expect(
				await screen.findByRole("heading", {
					level: 1,
					name: "Refreshed Skin",
				}),
			).toBeInTheDocument();
			expect(container.querySelector("aside")).toBe(aside);
		});

		it("keeps the loaded detail when a refresh fails", async () => {
			adminTextureLibraryServiceMock.getTexture
				.mockResolvedValueOnce(texture({ display_name: "Detail Skin" }))
				.mockRejectedValueOnce(new Error("refresh failed"));
			renderDetailPage("12");
			expect(
				await screen.findByRole("heading", { level: 1, name: "Detail Skin" }),
			).toBeInTheDocument();

			fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("refresh failed");
			});
			expect(
				screen.getByRole("heading", { level: 1, name: "Detail Skin" }),
			).toBeInTheDocument();
			expect(
				screen.queryByText("admin.textureLibraryDetailPage.notFoundTitle"),
			).not.toBeInTheDocument();
		});

		it("shows the unavailable state on a load error and retries on refresh", async () => {
			adminTextureLibraryServiceMock.getTexture.mockRejectedValueOnce(
				new Error("detail failed"),
			);
			renderDetailPage("12");

			expect(
				await screen.findByText("admin.textureLibraryDetailPage.notFoundTitle"),
			).toBeInTheDocument();
			expect(toastMock.error).toHaveBeenCalledWith("detail failed");

			adminTextureLibraryServiceMock.getTexture.mockResolvedValueOnce(
				texture({ display_name: "Recovered Skin" }),
			);
			fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));

			expect(
				await screen.findByRole("heading", {
					level: 1,
					name: "Recovered Skin",
				}),
			).toBeInTheDocument();
			expect(adminTextureLibraryServiceMock.getTexture).toHaveBeenCalledTimes(
				2,
			);
		});

		it("treats a canceled detail request as silent and shows the unavailable state", async () => {
			adminTextureLibraryServiceMock.getTexture.mockRejectedValueOnce(
				Object.assign(new Error("canceled"), { name: "AbortError" }),
			);
			renderDetailPage("12");

			expect(
				await screen.findByText("admin.textureLibraryDetailPage.notFoundTitle"),
			).toBeInTheDocument();
			expect(toastMock.error).not.toHaveBeenCalled();
		});

		it("aborts the detail request on unmount", async () => {
			const pending = deferred<ReturnType<typeof texture>>();
			adminTextureLibraryServiceMock.getTexture.mockReturnValue(
				pending.promise,
			);
			const { unmount } = renderDetailPage("12");

			const signal = adminTextureLibraryServiceMock.getTexture.mock
				.calls[0]?.[1] as AbortSignal;
			expect(signal.aborted).toBe(false);

			unmount();
			expect(signal.aborted).toBe(true);

			await act(async () => {
				pending.resolve(texture({ display_name: "Late Skin" }));
				await pending.promise;
			});
			expect(toastMock.error).not.toHaveBeenCalled();
		});

		it("shows the loading skeleton instead of the previous texture when switching ids", async () => {
			const second = deferred<ReturnType<typeof texture>>();
			adminTextureLibraryServiceMock.getTexture.mockImplementation(
				(id: number) =>
					id === 12
						? Promise.resolve(texture({ display_name: "Old Skin", id: 12 }))
						: second.promise,
			);
			render(
				<MemoryRouter initialEntries={["/app/admin/texture-library/12"]}>
					<DetailNavProbe />
					<Routes>
						<Route
							path="/app/admin/texture-library/:textureId"
							element={<AdminTextureLibraryTexturesPage mode="detail" />}
						/>
					</Routes>
				</MemoryRouter>,
			);

			expect(
				await screen.findByRole("heading", { level: 1, name: "Old Skin" }),
			).toBeInTheDocument();
			fireEvent.click(screen.getByRole("button", { name: "go to 13" }));
			await waitFor(() => {
				expect(adminTextureLibraryServiceMock.getTexture).toHaveBeenCalledWith(
					13,
					expect.any(AbortSignal),
				);
			});

			expect(
				screen.queryByRole("heading", { level: 1, name: "Old Skin" }),
			).not.toBeInTheDocument();
			expect(
				screen.queryByRole("heading", {
					level: 1,
					name: "admin.textureLibraryDetailPage.title",
				}),
			).toBeInTheDocument();

			await act(async () => {
				second.resolve(texture({ display_name: "New Skin", id: 13 }));
				await second.promise;
			});
			expect(
				await screen.findByRole("heading", { level: 1, name: "New Skin" }),
			).toBeInTheDocument();
		});

		it("discards a stale detail response after navigating to another texture", async () => {
			const first = deferred<ReturnType<typeof texture>>();
			const second = deferred<ReturnType<typeof texture>>();
			adminTextureLibraryServiceMock.getTexture.mockImplementation(
				(id: number) => (id === 12 ? first.promise : second.promise),
			);
			render(
				<MemoryRouter initialEntries={["/app/admin/texture-library/12"]}>
					<DetailNavProbe />
					<Routes>
						<Route
							path="/app/admin/texture-library/:textureId"
							element={<AdminTextureLibraryTexturesPage mode="detail" />}
						/>
					</Routes>
				</MemoryRouter>,
			);

			const firstSignal = adminTextureLibraryServiceMock.getTexture.mock
				.calls[0]?.[1] as AbortSignal;
			fireEvent.click(screen.getByRole("button", { name: "go to 13" }));
			await waitFor(() => {
				expect(adminTextureLibraryServiceMock.getTexture).toHaveBeenCalledWith(
					13,
					expect.any(AbortSignal),
				);
			});
			expect(firstSignal.aborted).toBe(true);

			await act(async () => {
				second.resolve(texture({ display_name: "New Skin", id: 13 }));
				await second.promise;
			});
			expect(
				await screen.findByRole("heading", { level: 1, name: "New Skin" }),
			).toBeInTheDocument();

			await act(async () => {
				first.resolve(texture({ display_name: "Old Skin", id: 12 }));
				await first.promise;
			});
			expect(
				screen.getByRole("heading", { level: 1, name: "New Skin" }),
			).toBeInTheDocument();
			expect(screen.queryByText("Old Skin")).not.toBeInTheDocument();
		});

		it("approves a pending texture from the detail page without reloading the list", async () => {
			adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
				texture({ display_name: "Detail Skin" }),
			);
			renderDetailPage("12");
			await screen.findByRole("heading", { level: 1, name: "Detail Skin" });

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
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});
			expect(
				await screen.findByText(
					"admin.textureLibraryTexturesPage.libraryStatus.published",
				),
			).toBeInTheDocument();
			expect(
				adminTextureLibraryServiceMock.listTextures,
			).not.toHaveBeenCalled();
			expect(adminTextureLibraryServiceMock.getTexture).toHaveBeenCalledTimes(
				1,
			);
		});

		it("renders detail fallbacks for missing uploader, tags, note, and cape-only metadata", async () => {
			adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
				texture({
					display_name: "",
					library_review_note: null,
					library_round_id: null,
					library_status: "published",
					name: "raw-cape-name",
					tags: [],
					texture_type: "cape",
					uploader: null,
				}),
			);
			renderDetailPage("12");

			expect(
				await screen.findByRole("heading", { level: 1, name: "raw-cape-name" }),
			).toBeInTheDocument();
			expect(
				screen.getByText("admin.textureLibraryTexturesPage.unknownUploader"),
			).toBeInTheDocument();
			expect(
				screen.getByText("admin.textureLibraryDetailPage.noTags"),
			).toBeInTheDocument();
			expect(
				screen.getByText("admin.textureLibraryTexturesPage.unpublishAction"),
			).toBeDisabled();
			expect(
				screen.getByText("admin.textureLibraryTexturesPage.approveAction"),
			).toBeDisabled();
			expect(
				screen.queryByText("admin.minecraftProfilePage.modelDefault"),
			).not.toBeInTheDocument();
			expect(screen.getByText("-")).toBeInTheDocument();
		});

		it("keeps the detail page on a delete failure and allows closing the dialog", async () => {
			adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
				texture({ display_name: "Detail Skin" }),
			);
			adminTextureLibraryServiceMock.deleteTexture.mockRejectedValueOnce(
				new Error("delete denied"),
			);
			renderDetailPage("12");
			await screen.findByRole("heading", { level: 1, name: "Detail Skin" });

			fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
			fireEvent.click(
				within(topDialog()).getByRole("button", { name: "common.delete" }),
			);

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("delete denied");
			});
			expect(document.querySelector("h1")).toHaveTextContent("Detail Skin");
			expect(screen.queryByTestId("library-route")).not.toBeInTheDocument();

			fireEvent.click(
				within(topDialog()).getByRole("button", { name: "common.cancel" }),
			);
			await waitFor(() => {
				expect(visibleDialogs()).toHaveLength(0);
			});
		});

		it("falls back to the library label when the return path is invalid", async () => {
			adminTextureLibraryServiceMock.getTexture.mockResolvedValue(
				texture({ display_name: "Detail Skin" }),
			);
			render(
				<MemoryRouter
					initialEntries={[
						{
							pathname: "/app/admin/texture-library/12",
							state: { returnTo: "https://example.test/escape" },
						},
					]}
				>
					<Routes>
						<Route
							path="/app/admin/texture-library/:textureId"
							element={<AdminTextureLibraryTexturesPage mode="detail" />}
						/>
					</Routes>
				</MemoryRouter>,
			);
			await screen.findByRole("heading", { level: 1, name: "Detail Skin" });

			expect(
				screen.getByRole("button", {
					name: "admin.textureLibraryDetailPage.backToLibrary",
				}),
			).toBeInTheDocument();
		});
	});
});
