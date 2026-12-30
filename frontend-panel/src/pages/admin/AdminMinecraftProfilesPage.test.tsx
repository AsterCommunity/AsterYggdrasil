import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AdminMinecraftProfilesPage from "@/pages/admin/AdminMinecraftProfilesPage";
import { adminLookupResource } from "@/services/adminLookupResource";

const adminMinecraftProfileServiceMock = vi.hoisted(() => ({
	list: vi.fn(),
	listTextures: vi.fn(),
}));

const adminUserServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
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

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminMinecraftProfileService: adminMinecraftProfileServiceMock,
		adminUserService: adminUserServiceMock,
	};
});

vi.mock("@/hooks/useApiError", () => ({
	handleApiError: vi.fn(),
}));

const owner = {
	created_at: "2026-06-14T00:00:00Z",
	email: "owner@example.com",
	email_standing: "proven",
	email_verified_at: null,
	id: 1,
	must_change_password: false,
	profile: {
		avatar: { source: "none", url_512: null, url_1024: null, version: 0 },
		display_name: "Owner Display",
	},
	profile_count: 1,
	role: "admin",
	session_version: 1,
	status: "active",
	updated_at: "2026-06-14T01:00:00Z",
	username: "owner",
};

const profile = {
	created_at: "2026-06-15T00:00:00Z",
	id: 7,
	name: "AdminOld",
	updated_at: "2026-06-15T00:00:00Z",
	user_id: 1,
	uuid: "profile-uuid",
};

function renderPage() {
	return render(
		<MemoryRouter initialEntries={["/app/admin/minecraft-profiles"]}>
			<Routes>
				<Route
					path="/app/admin/minecraft-profiles"
					element={<AdminMinecraftProfilesPage />}
				/>
				<Route
					path="/app/admin/minecraft-profiles/:uuid"
					element={<div>profile detail page</div>}
				/>
				<Route
					path="/app/admin/users/:id"
					element={<div>user detail page</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

describe("AdminMinecraftProfilesPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminLookupResource.invalidateAll();
		adminMinecraftProfileServiceMock.list.mockResolvedValue({
			items: [profile],
			limit: 20,
			next_cursor: null,
			total: 1,
		});
		adminUserServiceMock.get.mockResolvedValue(owner);
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValue([]);
	});

	it("loads identities with owning account links and texture badges", async () => {
		renderPage();

		expect(await screen.findByText("AdminOld")).toBeInTheDocument();
		expect(
			screen.getByRole("heading", {
				level: 1,
				name: "admin.minecraftProfilesPage.pageTitle",
			}),
		).toBeInTheDocument();
		expect(document.title).toContain("admin.minecraftProfilesPage.pageTitle");
		expect(screen.getByText("profile-uuid")).toBeInTheDocument();
		expect(adminMinecraftProfileServiceMock.list).toHaveBeenCalledWith(
			{
				limit: 20,
				after_id: undefined,
				query: undefined,
			},
			expect.any(AbortSignal),
		);
		const ownerLink = await screen.findByRole("link", {
			name: /Owner Display/,
		});
		expect(ownerLink).toHaveAttribute("href", "/app/admin/users/1");
		expect(screen.getByText("Owner Display")).toBeInTheDocument();
		expect(screen.getByText("@owner · #1")).toBeInTheDocument();
		expect(
			screen.queryByText("admin.minecraftProfilesPage.model"),
		).not.toBeInTheDocument();
		expect(screen.queryByText("wardrobe.type.skin")).not.toBeInTheDocument();
		expect(screen.queryByText("wardrobe.type.cape")).not.toBeInTheDocument();
	});

	it("loads the bound skin texture into the identity avatar", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValue([
			{
				source: "bound",
				texture_type: "skin",
				url: "/api/v1/texture-images/bound-skin",
			},
		]);
		renderPage();

		await screen.findByText("AdminOld");
		await waitFor(() => {
			expect(
				document.querySelector('img[src*="/api/v1/texture-images/bound-skin"]'),
			).not.toBeNull();
		});
		expect(adminMinecraftProfileServiceMock.listTextures).toHaveBeenCalledWith(
			"profile-uuid",
			expect.any(AbortSignal),
		);
	});

	it("opens the identity detail page when the row is clicked", async () => {
		renderPage();
		await screen.findByText("AdminOld");

		fireEvent.click(screen.getByText("AdminOld"));

		expect(await screen.findByText("profile detail page")).toBeInTheDocument();
	});

	it("opens the identity detail page from the row action", async () => {
		renderPage();
		await screen.findByText("AdminOld");

		fireEvent.click(
			screen.getByRole("button", { name: "admin.minecraftProfilesPage.open" }),
		);

		expect(await screen.findByText("profile detail page")).toBeInTheDocument();
	});

	it("keeps the owner link from opening the identity detail", async () => {
		renderPage();
		await screen.findByText("AdminOld");

		fireEvent.click(
			await screen.findByRole("link", {
				name: /Owner Display/,
			}),
		);

		expect(await screen.findByText("user detail page")).toBeInTheDocument();
	});

	it("searches with the committed query after debounce", async () => {
		renderPage();
		await screen.findByText("AdminOld");

		fireEvent.change(screen.getByRole("textbox"), {
			target: { value: "AdminOld" },
		});

		await waitFor(() => {
			expect(adminMinecraftProfileServiceMock.list).toHaveBeenLastCalledWith(
				{
					limit: 20,
					after_id: undefined,
					query: "AdminOld",
				},
				expect.any(AbortSignal),
			);
		});
	});
});
