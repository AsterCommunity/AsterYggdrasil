import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LibraryTexture } from "./libraryTextureView";
import { TextureTableHeader, TextureTableRow } from "./TextureTexturesTable";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (key: string) => key,
	}),
}));

function texture(overrides: Partial<LibraryTexture> = {}): LibraryTexture {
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

function renderRow(
	rowTexture: LibraryTexture = texture(),
	options: { loading?: boolean } = {},
) {
	const onApprove = vi.fn();
	const onDelete = vi.fn();
	const onOpen = vi.fn();
	const onReject = vi.fn();
	const onUnpublish = vi.fn();
	const view = render(
		<MemoryRouter>
			<table>
				<tbody>
					<TextureTableRow
						loading={options.loading ?? false}
						texture={rowTexture}
						onApprove={onApprove}
						onDelete={onDelete}
						onOpen={onOpen}
						onReject={onReject}
						onUnpublish={onUnpublish}
					/>
				</tbody>
			</table>
		</MemoryRouter>,
	);
	return {
		...view,
		onApprove,
		onDelete,
		onOpen,
		onReject,
		onUnpublish,
	};
}

describe("TextureTableHeader", () => {
	it("renders all texture table column labels", () => {
		render(
			<MemoryRouter>
				<table>
					<TextureTableHeader />
				</table>
			</MemoryRouter>,
		);

		expect(
			screen.getByText("admin.textureLibraryTexturesPage.texture"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.uploader"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.status"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.submittedAt"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.reviewedAt"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryTexturesPage.actions"),
		).toBeInTheDocument();
	});
});

describe("TextureTableRow", () => {
	beforeEach(() => {
		vi.clearAllMocks();
	});

	it("renders the texture identity, uploader, status, and review note", () => {
		renderRow(
			texture({
				display_name: "  ",
				id: 21,
				library_review_note: "needs a clearer skin",
				name: "fallback-name",
				texture_type: "cape",
			}),
		);

		expect(screen.getByText("fallback-name")).toBeInTheDocument();
		expect(screen.getByText(/wardrobe\.type\.cape/)).toBeInTheDocument();
		expect(screen.getByText(/#21/)).toBeInTheDocument();
		expect(screen.getByText(/64x64/)).toBeInTheDocument();
		expect(screen.getByText("Steve")).toBeInTheDocument();
		expect(screen.getByText("@steve · #1")).toBeInTheDocument();
		expect(
			screen.getByText(
				"admin.textureLibraryTexturesPage.libraryStatus.pending_review",
			),
		).toBeInTheDocument();
		expect(screen.getByText("needs a clearer skin")).toBeInTheDocument();
		expect(screen.getByTitle("2026-06-15T00:30:00Z")).toBeInTheDocument();
		expect(screen.getByTitle("2026-06-15T01:00:00Z")).toBeInTheDocument();
	});

	it("falls back to the unknown uploader label when no uploader exists", () => {
		renderRow(texture({ uploader: null }));

		expect(
			screen.getByText("admin.textureLibraryTexturesPage.unknownUploader"),
		).toBeInTheDocument();
	});

	it("offers review actions only for a pending texture with a library round", () => {
		renderRow();
		const approve = screen.getByRole("button", {
			name: "admin.textureLibraryTexturesPage.approveAction",
		});
		const reject = screen.getByRole("button", {
			name: "admin.textureLibraryTexturesPage.rejectAction",
		});
		const unpublish = screen.getByRole("button", {
			name: "admin.textureLibraryTexturesPage.unpublishAction",
		});
		const remove = screen.getByRole("button", { name: "common.delete" });

		expect(approve).toBeEnabled();
		expect(reject).toBeEnabled();
		expect(unpublish).toBeDisabled();
		expect(remove).toBeEnabled();
	});

	it("allows unpublish only for published textures with a library round", () => {
		renderRow(texture({ library_status: "published" }));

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
		).toBeEnabled();
	});

	it("disables every review action when the texture has no library round", () => {
		renderRow(
			texture({
				library_round_id: null,
				library_status: "published",
			}),
		);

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

	it("disables all row actions while a submission is loading", () => {
		renderRow(texture(), { loading: true });

		for (const name of [
			"admin.textureLibraryTexturesPage.approveAction",
			"admin.textureLibraryTexturesPage.rejectAction",
			"admin.textureLibraryTexturesPage.unpublishAction",
			"common.delete",
		]) {
			expect(screen.getByRole("button", { name })).toBeDisabled();
		}
	});

	it("opens the texture from the row click and keyboard activation", () => {
		const { onOpen } = renderRow();
		const row = screen.getByText("Review Skin").closest("tr") as HTMLElement;
		expect(row).toHaveAttribute("tabindex", "0");

		fireEvent.click(row);
		expect(onOpen).toHaveBeenCalledTimes(1);

		fireEvent.keyDown(row, { key: "Enter" });
		expect(onOpen).toHaveBeenCalledTimes(2);

		fireEvent.keyDown(row, { key: " " });
		expect(onOpen).toHaveBeenCalledTimes(3);

		fireEvent.keyDown(row, { key: "ArrowDown" });
		expect(onOpen).toHaveBeenCalledTimes(3);
	});

	it("ignores row keydown when the event was already prevented", () => {
		const { onOpen } = renderRow();
		const row = screen.getByText("Review Skin").closest("tr") as HTMLElement;

		const event = new KeyboardEvent("keydown", {
			bubbles: true,
			cancelable: true,
			key: "Enter",
		});
		event.preventDefault();
		fireEvent(row, event);

		expect(onOpen).not.toHaveBeenCalled();
	});

	it("runs each action without opening the row and stops button key events", () => {
		const { onApprove, onDelete, onOpen, onReject, unmount } = renderRow();

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
		);
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.rejectAction",
			}),
		);
		fireEvent.click(screen.getByRole("button", { name: "common.delete" }));

		expect(onApprove).toHaveBeenCalledTimes(1);
		expect(onReject).toHaveBeenCalledTimes(1);
		expect(onDelete).toHaveBeenCalledTimes(1);
		expect(onOpen).not.toHaveBeenCalled();

		fireEvent.keyDown(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.approveAction",
			}),
			{ key: "Enter" },
		);
		expect(onOpen).not.toHaveBeenCalled();

		unmount();
		const published = renderRow(texture({ library_status: "published" }));
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryTexturesPage.unpublishAction",
			}),
		);
		expect(published.onUnpublish).toHaveBeenCalledTimes(1);
		expect(published.onOpen).not.toHaveBeenCalled();
	});
});
