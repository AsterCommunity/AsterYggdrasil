import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AdminTextureLibraryReportsPage from "@/pages/admin/AdminTextureLibraryReportsPage";
import type { AdminTextureReportPage, TextureReportInfo } from "@/types/api";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const adminTextureLibraryServiceMock = vi.hoisted(() => ({
	acceptReport: vi.fn(),
	listReports: vi.fn(),
	rejectReport: vi.fn(),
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

function reportPage(
	items: TextureReportInfo[] = [report()],
): AdminTextureReportPage {
	return {
		items,
		limit: 20,
		next_cursor: null,
		total: items.length,
	};
}

function report(overrides: Partial<TextureReportInfo> = {}): TextureReportInfo {
	return {
		admin_note: null,
		created_at: "2026-06-15T00:00:00Z",
		handled_at: null,
		handler: null,
		id: 7,
		message: "copied from another site",
		reason: "copyright",
		reporter: {
			name: "Alex",
			public_uuid: "reporter-public-uuid",
		},
		status: "pending",
		texture: {
			created_at: "2026-06-15T00:00:00Z",
			display_name: "Reported Skin",
			file_size: 128,
			hash: "hash-reported",
			height: 64,
			id: 12,
			library_review_note: null,
			library_reviewed_at: "2026-06-15T01:00:00Z",
			library_status: "published",
			library_submitted_at: "2026-06-15T00:30:00Z",
			mime_type: "image/png",
			name: "Reported Skin",
			preview_url: "/textures/reported-preview.png",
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
				public_uuid: "uploader-public-uuid",
				username: "steve",
			},
			url: "/textures/reported.png",
			visibility: "public",
			width: 64,
		},
		texture_id: 12,
		texture_snapshot: {
			display_name: "Reported Skin",
			hash: "hash-reported",
			image_url: "/api/v1/admin/textures/12/image",
			owner: {
				name: "Steve",
				public_uuid: "uploader-public-uuid",
			},
			owner_user_id: 1,
			texture_id: 12,
			texture_model: "slim",
			texture_type: "skin",
		},
		updated_at: "2026-06-15T00:00:00Z",
		...overrides,
	};
}

function LocationProbe() {
	const location = useLocation();
	return <span data-testid="location-search">{location.search}</span>;
}

function renderPage(initialEntry = "/app/admin/texture-library/reports") {
	render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<LocationProbe />
			<AdminTextureLibraryReportsPage />
		</MemoryRouter>,
	);
}

function openDialogs() {
	return screen
		.queryAllByRole("dialog", { hidden: true })
		.filter((element) => !element.hasAttribute("hidden"));
}

function topDialog() {
	const dialog = openDialogs().at(-1);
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

describe("AdminTextureLibraryReportsPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminTextureLibraryServiceMock.listReports.mockResolvedValue(reportPage());
		adminTextureLibraryServiceMock.acceptReport.mockResolvedValue(
			report({
				admin_note: "confirmed",
				handled_at: "2026-06-15T02:00:00Z",
				handler: { name: "Admin", public_uuid: "admin-public-uuid" },
				status: "accepted",
			}),
		);
		adminTextureLibraryServiceMock.rejectReport.mockResolvedValue(
			report({ status: "rejected" }),
		);
	});

	it("loads pending reports by default", async () => {
		renderPage();

		await screen.findByText("Reported Skin");

		expect(adminTextureLibraryServiceMock.listReports).toHaveBeenCalledWith(
			{
				after_created_at: undefined,
				after_id: undefined,
				limit: 20,
				reason: undefined,
				status: "pending",
			},
			expect.any(AbortSignal),
		);
		expect(
			screen.getByText("admin.textureLibraryReportsPage.reason.copyright"),
		).toBeInTheDocument();
	});

	it("accepts a pending report and sends the handling note", async () => {
		renderPage();
		await screen.findByText("Reported Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		const dialog = topDialog();
		fireEvent.change(
			within(dialog).getByLabelText(
				"admin.textureLibraryReportsPage.adminNote",
			),
			{
				target: { value: "  confirmed  " },
			},
		);
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);

		await waitFor(() => {
			expect(adminTextureLibraryServiceMock.acceptReport).toHaveBeenCalledWith(
				7,
				{
					admin_note: "confirmed",
				},
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryReportsPage.acceptSuccess",
		);
	});

	it("shows the empty state, recovers from a list error via refresh", async () => {
		adminTextureLibraryServiceMock.listReports.mockRejectedValueOnce(
			new Error("reports failed"),
		);

		renderPage();

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("reports failed");
		});
		expect(
			await screen.findByText("admin.textureLibraryReportsPage.emptyTitle"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryReportsPage.emptyDescription"),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));

		expect(await screen.findByText("Reported Skin")).toBeInTheDocument();
		expect(adminTextureLibraryServiceMock.listReports).toHaveBeenCalledTimes(2);
	});

	it("filters by status and reason, shows filtered empty state, and resets filters", async () => {
		renderPage();
		await screen.findByText("Reported Skin");

		adminTextureLibraryServiceMock.listReports.mockResolvedValue(
			reportPage([]),
		);
		// Open the filter popover via the shared show-filters label.
		fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
		await chooseOption(
			"admin.textureLibraryReportsPage.statusLabel",
			"admin.textureLibraryReportsPage.status.accepted",
		);
		await waitFor(() => {
			expect(
				adminTextureLibraryServiceMock.listReports,
			).toHaveBeenLastCalledWith(
				expect.objectContaining({ status: "accepted" }),
				expect.any(AbortSignal),
			);
		});
		expect(
			await screen.findByText(
				"admin.textureLibraryReportsPage.filteredEmptyTitle",
			),
		).toBeInTheDocument();

		await chooseOption(
			"admin.textureLibraryReportsPage.reasonLabel",
			"admin.textureLibraryReportsPage.reason.copyright",
		);
		await waitFor(() => {
			expect(
				adminTextureLibraryServiceMock.listReports,
			).toHaveBeenLastCalledWith(
				expect.objectContaining({
					reason: "copyright",
					status: "accepted",
				}),
				expect.any(AbortSignal),
			);
		});

		fireEvent.click(screen.getByRole("button", { name: "admin.clearFilters" }));
		await waitFor(() => {
			expect(
				adminTextureLibraryServiceMock.listReports,
			).toHaveBeenLastCalledWith(
				expect.objectContaining({ reason: undefined, status: "pending" }),
				expect.any(AbortSignal),
			);
		});
	});

	it("changes the report page size from pagination", async () => {
		renderPage();
		await screen.findByText("Reported Skin");

		await chooseOption(
			"admin.pagination.pageSize",
			'admin.pagination.pageSizeOption {"count":50}',
		);
		await waitFor(() => {
			expect(
				adminTextureLibraryServiceMock.listReports,
			).toHaveBeenLastCalledWith(
				expect.objectContaining({ limit: 50 }),
				expect.any(AbortSignal),
			);
		});
	});

	it("rejects a pending report with a trimmed handling note", async () => {
		adminTextureLibraryServiceMock.rejectReport.mockResolvedValueOnce(
			report({ admin_note: "not spam", status: "rejected" }),
		);
		renderPage();
		await screen.findByText("Reported Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.rejectAction",
			}),
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText("admin.textureLibraryReportsPage.rejectTitle"),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText(
				"admin.textureLibraryReportsPage.rejectDescription",
			),
		).toBeInTheDocument();
		fireEvent.change(
			within(dialog).getByLabelText(
				"admin.textureLibraryReportsPage.adminNote",
			),
			{ target: { value: "  not spam  " } },
		);
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryReportsPage.rejectAction",
			}),
		);

		await waitFor(() => {
			expect(adminTextureLibraryServiceMock.rejectReport).toHaveBeenCalledWith(
				7,
				{ admin_note: "not spam" },
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.textureLibraryReportsPage.rejectSuccess",
		);
		await waitFor(() => {
			expect(openDialogs()).toHaveLength(0);
		});
		await waitFor(() => {
			expect(adminTextureLibraryServiceMock.listReports).toHaveBeenCalledTimes(
				2,
			);
		});
	});

	it("clears a draft note on cancel and re-prefills from the report", async () => {
		adminTextureLibraryServiceMock.listReports.mockResolvedValue(
			reportPage([report({ admin_note: "existing note" })]),
		);
		renderPage();
		await screen.findByText("Reported Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		let dialog = topDialog();
		const note = within(dialog).getByLabelText(
			"admin.textureLibraryReportsPage.adminNote",
		);
		expect(note).toHaveValue("existing note");
		fireEvent.change(note, { target: { value: "unsaved draft" } });
		fireEvent.click(
			within(dialog).getByRole("button", { name: "common.cancel" }),
		);
		await waitFor(() => {
			expect(openDialogs()).toHaveLength(0);
		});

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		dialog = topDialog();
		expect(
			within(dialog).getByLabelText(
				"admin.textureLibraryReportsPage.adminNote",
			),
		).toHaveValue("existing note");
		expect(adminTextureLibraryServiceMock.acceptReport).not.toHaveBeenCalled();
	});

	it("keeps the dialog open and re-enables submission after an accept failure", async () => {
		adminTextureLibraryServiceMock.acceptReport.mockRejectedValueOnce(
			new Error("accept failed"),
		);
		renderPage();
		await screen.findByText("Reported Skin");

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("accept failed");
		});
		expect(openDialogs()).toHaveLength(1);
		expect(
			within(topDialog()).getByLabelText(
				"admin.textureLibraryReportsPage.adminNote",
			),
		).toBeEnabled();
		expect(
			within(topDialog()).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		).toBeEnabled();
		expect(adminTextureLibraryServiceMock.listReports).toHaveBeenCalledTimes(1);
	});

	it("renders missing texture, missing reporter, and handled report fallbacks", async () => {
		adminTextureLibraryServiceMock.listReports.mockResolvedValue(
			reportPage([
				report({
					admin_note: null,
					id: 8,
					message: null,
					reporter: null,
					texture: null,
					texture_id: 99,
					texture_snapshot: {
						display_name: null,
						hash: "hash-reported",
						image_url: "/api/v1/admin/textures/99/image",
						owner: {
							name: "Steve",
							public_uuid: "uploader-public-uuid",
						},
						owner_user_id: 1,
						texture_id: 99,
						texture_model: "slim",
						texture_type: "skin",
					},
				}),
				report({
					handled_at: "2026-06-15T02:00:00Z",
					id: 9,
					status: "accepted",
				}),
			]),
		);
		adminTextureLibraryServiceMock.acceptReport.mockResolvedValueOnce(
			report({ id: 8, status: "accepted", texture: null, texture_id: 99 }),
		);
		renderPage();

		expect(
			await screen.findByText("admin.textureLibraryReportsPage.missingTexture"),
		).toBeInTheDocument();
		expect(screen.getByText(/#99/)).toBeInTheDocument();
		expect(
			screen.getByText(/admin\.textureLibraryReportsPage\.snapshotHash/),
		).toBeInTheDocument();
		expect(
			screen.getByText(/admin\.textureLibraryReportsPage\.snapshotOwner/),
		).toBeInTheDocument();
		expect(
			screen.getByTestId("admin-report-texture-evidence-8"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.textureLibraryReportsPage.unknownUser"),
		).toBeInTheDocument();

		const rows = screen.getAllByRole("row");
		// rows[0] is the header row; pending report first, handled second.
		const pendingRow = rows[1] as HTMLElement;
		const handledRow = rows[2] as HTMLElement;
		expect(
			within(handledRow).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		).toBeDisabled();
		expect(
			within(handledRow).getByRole("button", {
				name: "admin.textureLibraryReportsPage.rejectAction",
			}),
		).toBeDisabled();
		expect(
			within(pendingRow).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		).toBeEnabled();

		fireEvent.click(
			within(pendingRow).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		const dialog = topDialog();
		expect(
			within(dialog).getByText(
				"admin.textureLibraryReportsPage.missingTexture",
			),
		).toBeInTheDocument();
		fireEvent.click(
			within(dialog).getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);

		await waitFor(() => {
			expect(adminTextureLibraryServiceMock.acceptReport).toHaveBeenCalledWith(
				8,
				{ admin_note: null },
			);
		});
	});

	it("renders snapshot fallbacks without an owner or retained image", async () => {
		adminTextureLibraryServiceMock.listReports.mockResolvedValue(
			reportPage([
				report({
					id: 10,
					texture: null,
					texture_id: 100,
					texture_snapshot: {
						display_name: null,
						hash: "abcdef0123456789",
						image_url: null,
						owner: null,
						owner_user_id: 42,
						texture_id: 100,
						texture_model: "default",
						texture_type: "cape",
					},
				}),
			]),
		);
		renderPage();

		expect(
			await screen.findByText("admin.textureLibraryReportsPage.missingTexture"),
		).toBeInTheDocument();
		expect(screen.getByText(/#42/)).toBeInTheDocument();
		expect(
			screen.queryByTestId("admin-report-texture-evidence-10"),
		).not.toBeInTheDocument();
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.textureLibraryReportsPage.acceptAction",
			}),
		);
		expect(
			within(topDialog()).getByText(
				"admin.textureLibraryReportsPage.missingTexture",
			),
		).toBeInTheDocument();
	});

	it("restores report filters and page size from the URL", async () => {
		renderPage(
			"/app/admin/texture-library/reports?status=accepted&reason=copyright&pageSize=50",
		);

		await screen.findByText("Reported Skin");
		expect(adminTextureLibraryServiceMock.listReports).toHaveBeenCalledWith(
			{
				after_created_at: undefined,
				after_id: undefined,
				limit: 50,
				reason: "copyright",
				status: "accepted",
			},
			expect.any(AbortSignal),
		);
	});

	it("writes report filter changes to the URL", async () => {
		renderPage();
		await screen.findByText("Reported Skin");

		fireEvent.click(screen.getByRole("button", { name: "admin.showFilters" }));
		await chooseOption(
			"admin.textureLibraryReportsPage.statusLabel",
			"admin.textureLibraryReportsPage.status.accepted",
		);

		await waitFor(() => {
			expect(screen.getByTestId("location-search")).toHaveTextContent(
				"status=accepted",
			);
		});
	});
});
