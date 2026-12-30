import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AdminMinecraftProfilePage from "@/pages/admin/AdminMinecraftProfilePage";
import { adminLookupResource } from "@/services/adminLookupResource";
import { deferred } from "@/test/deferred";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const adminMinecraftProfileServiceMock = vi.hoisted(() => ({
	delete: vi.fn(),
	deleteTexture: vi.fn(),
	get: vi.fn(),
	listTextures: vi.fn(),
	rename: vi.fn(),
}));

const adminUserServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

vi.mock("@/hooks/useApiError", () => ({
	getApiErrorMessage: (error: unknown) =>
		error instanceof Error ? error.message : String(error),
	handleApiError: (error: unknown) => {
		const message = error instanceof Error ? error.message : String(error);
		toastMock.error(message);
	},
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
		<div
			data-testid="minecraft-preview"
			data-cape-url={capeUrl ?? ""}
			data-player-name={playerName ?? ""}
			data-skin-url={skinUrl ?? ""}
		>
			{label}
		</div>
	),
}));

const baseProfile = {
	created_at: "2026-06-15T00:00:00Z",
	id: 7,
	name: "AdminOld",
	updated_at: "2026-06-15T00:00:00Z",
	user_id: 1,
	uuid: "profile-uuid",
};

const ownerUser = {
	email_standing: "proven",
	created_at: "2026-06-14T00:00:00Z",
	email: "owner@example.com",
	email_verified_at: null,
	id: 1,
	must_change_password: false,
	profile: {
		avatar: {
			source: "custom",
			url_1024: "/admin/avatars/users/1/1024",
			url_512: "/admin/avatars/users/1/512",
			version: 1,
		},
		display_name: "Owner Display",
	},
	profile_count: 1,
	role: "admin",
	session_version: 1,
	status: "active",
	updated_at: "2026-06-14T01:00:00Z",
	username: "owner",
};

function texture(overrides: Record<string, unknown> = {}) {
	return {
		created_at: "2026-06-15T00:00:00Z",
		display_name: "Bound Skin",
		file_size: 128,
		hash: "texture-hash",
		height: 64,
		id: 7,
		mime_type: "image/png",
		name: "Bound Skin",
		profile_id: 7,
		profile_name: "AdminOld",
		profile_uuid: "profile-uuid",
		source: "bound",
		texture_id: 107,
		texture_model: "default",
		texture_type: "skin",
		updated_at: "2026-06-15T00:00:00Z",
		url: "/textures/skin.png",
		visibility: "private",
		width: 64,
		...overrides,
	};
}

function renderPage(
	initialEntry:
		| string
		| {
				pathname: string;
				state?: Record<string, unknown>;
		  } = "/app/admin/minecraft-profiles/profile-uuid",
) {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route
					path="/app/admin/minecraft-profiles/:uuid"
					element={<AdminMinecraftProfilePage />}
				/>
				<Route path="/app/admin/users" element={<div>users page</div>} />
				<Route
					path="/app/admin/users/:id"
					element={<div>user detail page</div>}
				/>
				<Route
					path="/app/admin/minecraft-profiles"
					element={<div>profiles page</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

describe("AdminMinecraftProfilePage rename workflow", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminLookupResource.invalidateAll();
		adminMinecraftProfileServiceMock.get.mockResolvedValue(baseProfile);
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValue([]);
		adminUserServiceMock.get.mockResolvedValue(ownerUser);
		adminMinecraftProfileServiceMock.rename.mockResolvedValue({
			...baseProfile,
			name: "AdminNew",
			updated_at: "2026-06-15T00:01:00Z",
		});
	});

	it("renames an admin profile and refreshes the page state", async () => {
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "Rename identity",
			}),
		);

		const dialog = screen.getByRole("dialog");
		const input = within(dialog).getByLabelText("Player name");
		expect(input).toHaveValue("AdminOld");
		fireEvent.change(input, { target: { value: " AdminNew " } });
		fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

		await waitFor(() => {
			expect(adminMinecraftProfileServiceMock.rename).toHaveBeenCalledWith(
				"profile-uuid",
				{ name: "AdminNew" },
			);
		});
		expect(
			await screen.findByRole("heading", { level: 1, name: "AdminNew" }),
		).toBeInTheDocument();
		expect(toastMock.success).toHaveBeenCalledWith("Identity renamed");
	});

	it("uses the shared preview panel with bound skin and cape textures", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({ texture_type: "skin", url: "/textures/skin.png" }),
			texture({
				display_name: "Bound Cape",
				hash: "cape-hash",
				id: 8,
				name: "Bound Cape",
				texture_id: 108,
				texture_type: "cape",
				url: "/textures/cape.png",
			}),
		]);

		renderPage();

		const preview = await screen.findByTestId("minecraft-preview");
		expect(preview).toHaveTextContent("Identity preview");
		expect(preview).toHaveAttribute("data-player-name", "AdminOld");
		expect(preview).toHaveAttribute("data-skin-url", "/textures/skin.png");
		expect(preview).toHaveAttribute("data-cape-url", "/textures/cape.png");
		expect(screen.getByText("Identity record")).toBeInTheDocument();
		expect(screen.getByText("Bound textures")).toBeInTheDocument();
		expect(screen.getByText("Bound Skin")).toBeInTheDocument();
		expect(screen.getByText("Bound Cape")).toBeInTheDocument();
		expect(
			screen.getAllByRole("link", {
				name: "Open",
			})[0],
		).toHaveAttribute("href", "/app/admin/texture-library/107");
	});

	it("shows the owner user like the admin users table identity cell", async () => {
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		expect(adminUserServiceMock.get).toHaveBeenCalledWith(
			1,
			expect.any(AbortSignal),
		);
		expect(
			document.querySelector('img[src*="/api/v1/admin/avatars/users/1/512"]'),
		).toBeInTheDocument();
		expect(screen.getByText("Owner Display")).toBeInTheDocument();
		expect(screen.getByText("@owner · #1")).toBeInTheDocument();
		expect(screen.getByRole("link", { name: /Owner Display/ })).toHaveAttribute(
			"href",
			"/app/admin/users/1",
		);
	});

	it("formats profile timestamps instead of showing raw ISO strings", async () => {
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		expect(screen.queryByText(baseProfile.created_at)).not.toBeInTheDocument();
		expect(screen.queryByText(baseProfile.updated_at)).not.toBeInTheDocument();
		for (const time of screen.getAllByTitle(baseProfile.created_at)) {
			expect(time).toHaveAttribute("datetime", baseProfile.created_at);
		}
	});

	it("passes the bound slim skin texture to the profile preview", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({
				texture_model: "slim",
				texture_type: "skin",
				url: "/textures/slim-skin.png",
			}),
		]);

		renderPage();

		expect(await screen.findByTestId("minecraft-preview")).toHaveAttribute(
			"data-skin-url",
			"/textures/slim-skin.png",
		);
	});

	it("labels bound textures by type and localizes default placeholders", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({
				display_name: null,
				texture_type: "skin",
				texture_model: "default",
				source: "default",
				name: "14b3cb1aec80127d",
			}),
			texture({
				display_name: "",
				texture_type: "cape",
				texture_model: "slim",
				source: "bound",
				name: "737bc8b711806ea6",
			}),
		]);

		renderPage();

		await screen.findByTestId("minecraft-preview");
		expect(screen.getByText("Skin")).toBeInTheDocument();
		expect(screen.getByText("Cape")).toBeInTheDocument();
		expect(screen.getByText("Default texture")).toBeInTheDocument();
		expect(screen.getByText("Classic model")).toBeInTheDocument();
		expect(screen.queryByText("default")).not.toBeInTheDocument();
		expect(screen.queryByText("slim")).not.toBeInTheDocument();
		expect(
			screen.getByTestId("admin-profile-texture-avatar-skin-7"),
		).toBeInTheDocument();
	});

	it("opens profile deletion from the preview detail panel", async () => {
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "Delete identity",
			}),
		);

		expect(
			screen.getByRole("dialog", {
				name: "Delete this Minecraft identity?",
			}),
		).toBeInTheDocument();
	});

	it("returns to the owner user detail page when opened from a user", async () => {
		renderPage({
			pathname: "/app/admin/minecraft-profiles/profile-uuid",
			state: { returnTo: "/app/admin/users/1" },
		});

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "Back to owner",
			}),
		);

		expect(await screen.findByText("user detail page")).toBeInTheDocument();
	});

	it("keeps long profile labels constrained on narrow layouts", async () => {
		const longName = "AdminProfileWithAnAbsurdlyLongUnbrokenNameForMobile";
		const longUuid = "16eb7a7fa2124230959738ebe4e1b2d0";
		adminMinecraftProfileServiceMock.get.mockResolvedValueOnce({
			...baseProfile,
			name: longName,
			uuid: longUuid,
		});

		renderPage();

		expect(
			await screen.findByRole("heading", { level: 1, name: longName }),
		).toHaveClass("break-words");
		expect(screen.getByDisplayValue(longUuid)).toHaveClass("font-mono");
		expect(screen.getAllByDisplayValue(longUuid)).toHaveLength(1);
		expect(
			screen.getByRole("button", {
				name: "Rename identity",
			}),
		).toHaveClass("w-full", "sm:w-auto");
	});

	it("does not submit admin rename when cancelled or blank", async () => {
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "Rename identity",
			}),
		);

		let dialog = screen.getByRole("dialog");
		fireEvent.change(within(dialog).getByLabelText("Player name"), {
			target: { value: "" },
		});
		expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

		await waitFor(() => {
			expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
		});
		expect(adminMinecraftProfileServiceMock.rename).not.toHaveBeenCalled();

		fireEvent.click(
			screen.getByRole("button", {
				name: "Rename identity",
			}),
		);
		dialog = screen.getByRole("dialog");
		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

		expect(adminMinecraftProfileServiceMock.rename).not.toHaveBeenCalled();
	});

	it("keeps admin rename dialog open and surfaces API errors", async () => {
		adminMinecraftProfileServiceMock.rename.mockRejectedValueOnce(
			new Error("profile name already exists"),
		);
		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(
			screen.getByRole("button", {
				name: "Rename identity",
			}),
		);
		const dialog = screen.getByRole("dialog");
		fireEvent.change(within(dialog).getByLabelText("Player name"), {
			target: { value: "TakenName" },
		});
		fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith(
				"profile name already exists",
			);
		});
		expect(screen.getByRole("dialog")).toBeInTheDocument();
	});

	it("renders the missing UUID state when the route carries no identity id", async () => {
		render(
			<MemoryRouter initialEntries={["/app/admin/minecraft-profiles"]}>
				<Routes>
					<Route
						path="/app/admin/minecraft-profiles"
						element={<AdminMinecraftProfilePage />}
					/>
				</Routes>
			</MemoryRouter>,
		);

		expect(
			await screen.findByText("No identity UUID was provided."),
		).toBeInTheDocument();
		expect(
			screen.getByRole("heading", { name: "Minecraft identity" }),
		).toBeInTheDocument();
		expect(adminMinecraftProfileServiceMock.get).not.toHaveBeenCalled();

		const whitespace = render(
			<MemoryRouter initialEntries={["/app/admin/minecraft-profiles/%20%20"]}>
				<Routes>
					<Route
						path="/app/admin/minecraft-profiles/:uuid"
						element={<AdminMinecraftProfilePage />}
					/>
				</Routes>
			</MemoryRouter>,
		);
		expect(
			await screen.findAllByText("No identity UUID was provided."),
		).toHaveLength(2);
		expect(adminMinecraftProfileServiceMock.get).not.toHaveBeenCalled();
		whitespace.unmount();
	});

	it("surfaces a profile load failure and recovers on refresh", async () => {
		adminMinecraftProfileServiceMock.get.mockRejectedValueOnce(
			new Error("profile load failed"),
		);

		renderPage();

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("profile load failed");
		});
		expect(
			screen.getByRole("heading", { level: 1, name: "Minecraft identity" }),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Rename identity" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "Delete identity" }),
		).toBeDisabled();
		expect(
			screen.getByText("No textures are bound to this identity."),
		).toBeInTheDocument();

		fireEvent.click(screen.getAllByRole("button", { name: "Refresh" })[0]);

		expect(
			await screen.findByRole("heading", { level: 1, name: "AdminOld" }),
		).toBeInTheDocument();
		expect(adminMinecraftProfileServiceMock.get).toHaveBeenCalledTimes(2);
	});

	it("ignores canceled profile loads without surfacing an error", async () => {
		adminMinecraftProfileServiceMock.get.mockRejectedValueOnce(
			Object.assign(new Error("canceled"), { name: "AbortError" }),
		);

		renderPage();

		await waitFor(() => {
			expect(
				screen.getByRole("button", { name: "Delete identity" }),
			).toBeDisabled();
		});
		expect(toastMock.error).not.toHaveBeenCalled();
		expect(
			screen.getByRole("heading", { level: 1, name: "Minecraft identity" }),
		).toBeInTheDocument();
	});

	it("aborts the profile request when the page unmounts", async () => {
		const pending = deferred<typeof baseProfile>();
		adminMinecraftProfileServiceMock.get.mockReturnValueOnce(pending.promise);

		const { unmount } = renderPage();
		const signal = adminMinecraftProfileServiceMock.get.mock.calls[0]?.[1] as
			| AbortSignal
			| undefined;
		expect(signal?.aborted).toBe(false);

		unmount();
		expect(signal?.aborted).toBe(true);
	});

	it("falls back to the numeric owner id when the owner lookup fails", async () => {
		adminUserServiceMock.get.mockRejectedValueOnce(new Error("owner failed"));

		renderPage();

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		expect(screen.getByText("#1")).toBeInTheDocument();
		expect(toastMock.error).not.toHaveBeenCalled();
		expect(
			screen.queryByRole("link", { name: /Owner Display/ }),
		).not.toBeInTheDocument();
	});

	it("deletes the profile after confirmation and navigates back to users", async () => {
		adminMinecraftProfileServiceMock.delete.mockResolvedValueOnce(undefined);

		renderPage();
		await screen.findByRole("heading", { level: 1, name: "AdminOld" });

		fireEvent.click(screen.getByRole("button", { name: "Delete identity" }));
		const dialog = screen.getByRole("dialog", {
			name: "Delete this Minecraft identity?",
		});
		expect(
			within(dialog).getByText(
				"This unbinds the identity's textures; you will no longer be able to play as this character.",
			),
		).toBeInTheDocument();
		fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

		await waitFor(() => {
			expect(adminMinecraftProfileServiceMock.delete).toHaveBeenCalledWith(
				"profile-uuid",
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith("Identity deleted");
		expect(await screen.findByText("users page")).toBeInTheDocument();
	});

	it("keeps the profile page open and reports deletion failures", async () => {
		adminMinecraftProfileServiceMock.delete.mockRejectedValueOnce(
			new Error("delete profile failed"),
		);

		renderPage();
		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(screen.getByRole("button", { name: "Delete identity" }));
		const dialog = screen.getByRole("dialog", {
			name: "Delete this Minecraft identity?",
		});
		fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("delete profile failed");
		});
		expect(
			screen.getByRole("heading", { level: 1, name: "AdminOld" }),
		).toBeInTheDocument();
		expect(screen.queryByText("users page")).not.toBeInTheDocument();
		await waitFor(() => {
			expect(
				screen.queryByRole("dialog", {
					name: "Delete this Minecraft identity?",
				}),
			).not.toBeInTheDocument();
		});
	});

	it("deletes a bound texture and reloads the profile", async () => {
		adminMinecraftProfileServiceMock.listTextures
			.mockResolvedValueOnce([
				texture({ texture_type: "skin", url: "/textures/skin.png" }),
			])
			.mockResolvedValueOnce([]);
		adminMinecraftProfileServiceMock.deleteTexture.mockResolvedValueOnce(
			undefined,
		);

		renderPage();
		await screen.findByText("Bound Skin");
		fireEvent.click(screen.getByRole("button", { name: "Delete" }));
		const dialog = screen.getByRole("dialog", {
			name: "Delete this texture?",
		});
		expect(
			within(dialog).getByText(
				"The SKIN binding will be removed from this identity.",
			),
		).toBeInTheDocument();
		fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

		await waitFor(() => {
			expect(
				adminMinecraftProfileServiceMock.deleteTexture,
			).toHaveBeenCalledWith("profile-uuid", "skin");
		});
		expect(toastMock.success).toHaveBeenCalledWith("SKIN deleted");
		await waitFor(() => {
			expect(adminMinecraftProfileServiceMock.get).toHaveBeenCalledTimes(2);
		});
		expect(
			await screen.findByText("No textures are bound to this identity."),
		).toBeInTheDocument();
	});

	it("keeps the bound texture and reports deletion failures", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({ texture_type: "cape", url: "/textures/cape.png" }),
		]);
		adminMinecraftProfileServiceMock.deleteTexture.mockRejectedValueOnce(
			new Error("texture delete failed"),
		);

		renderPage();
		await screen.findByText("Bound Skin");
		fireEvent.click(screen.getByRole("button", { name: "Delete" }));
		const dialog = screen.getByRole("dialog", {
			name: "Delete this texture?",
		});
		fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("texture delete failed");
		});
		expect(screen.getByText("Bound Skin")).toBeInTheDocument();
		expect(adminMinecraftProfileServiceMock.get).toHaveBeenCalledTimes(1);
	});

	it("links default textures to their raw URL and disables their deletion", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({
				source: "default",
				texture_type: "skin",
				url: "/textures/default-skin.png",
			}),
			texture({
				id: 8,
				source: "bound",
				texture_id: 108,
				texture_type: "cape",
				url: "/textures/bound-cape.png",
			}),
		]);

		renderPage();
		await screen.findByText("Default texture");

		const links = screen.getAllByRole("link", { name: "Open" });
		expect(links[0]).toHaveAttribute("href", "/textures/default-skin.png");
		expect(links[0]).toHaveAttribute("target", "_blank");
		expect(links[1]).toHaveAttribute("href", "/app/admin/texture-library/108");
		expect(links[1]).not.toHaveAttribute("target");

		const deleteButtons = screen.getAllByRole("button", { name: "Delete" });
		expect(deleteButtons).toHaveLength(2);
		expect(deleteButtons[0]).toBeDisabled();
		expect(deleteButtons[1]).toBeEnabled();
	});

	it("returns to the identities list when opened from a profile list", async () => {
		renderPage({
			pathname: "/app/admin/minecraft-profiles/profile-uuid",
			state: { returnTo: "/app/admin/minecraft-profiles" },
		});

		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		fireEvent.click(screen.getByRole("button", { name: "Back to identities" }));

		expect(await screen.findByText("profiles page")).toBeInTheDocument();
	});

	it("closes the texture delete dialog on cancel without calling the service", async () => {
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValueOnce([
			texture({ texture_type: "skin", url: "/textures/skin.png" }),
		]);

		renderPage();
		await screen.findByText("Bound Skin");
		fireEvent.click(screen.getByRole("button", { name: "Delete" }));
		const dialog = screen.getByRole("dialog", {
			name: "Delete this texture?",
		});
		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

		await waitFor(() => {
			expect(
				screen.queryByRole("dialog", { name: "Delete this texture?" }),
			).not.toBeInTheDocument();
		});
		expect(
			adminMinecraftProfileServiceMock.deleteTexture,
		).not.toHaveBeenCalled();
	});

	it("refreshes the owner lookup with force when the page is refreshed", async () => {
		renderPage();
		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		expect(adminUserServiceMock.get).toHaveBeenCalledTimes(1);

		fireEvent.click(screen.getAllByRole("button", { name: "Refresh" })[0]);

		await waitFor(() => {
			expect(adminMinecraftProfileServiceMock.get).toHaveBeenCalledTimes(2);
		});
		await waitFor(() => {
			expect(adminUserServiceMock.get).toHaveBeenCalledTimes(2);
		});
	});

	it("keeps the loaded identity when a refresh fails", async () => {
		renderPage();
		await screen.findByRole("heading", { level: 1, name: "AdminOld" });
		adminMinecraftProfileServiceMock.get.mockRejectedValueOnce(
			new Error("refresh failed"),
		);

		fireEvent.click(screen.getAllByRole("button", { name: "Refresh" })[0]);

		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("refresh failed");
		});
		expect(
			screen.getByRole("heading", { level: 1, name: "AdminOld" }),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Rename identity" }),
		).toBeEnabled();
	});
});
