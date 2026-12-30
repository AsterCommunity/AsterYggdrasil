import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMock = vi.hoisted(() => ({
	deleteRequest: vi.fn(),
	downloadFile: vi.fn(),
	get: vi.fn(),
	patch: vi.fn(),
	post: vi.fn(),
	put: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		downloadFile: apiMock.downloadFile,
		api: {
			delete: apiMock.deleteRequest,
			get: apiMock.get,
			patch: apiMock.patch,
			post: apiMock.post,
			put: apiMock.put,
		},
	};
});

beforeEach(() => {
	apiMock.deleteRequest.mockReset();
	apiMock.downloadFile.mockReset();
	apiMock.get.mockReset();
	apiMock.patch.mockReset();
	apiMock.post.mockReset();
	apiMock.put.mockReset();
	vi.resetModules();
});

const emptyPage = { items: [], limit: 20, next_cursor: null, total: 0 };

describe("admin audit, overview and config services", () => {
	it("forwards audit log filters, pagination and the abort signal", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue(emptyPage);
		const { adminAuditService } = await import("./adminService");

		await adminAuditService.list(
			{
				action: "user_login",
				after: "cursor-1",
				after_created_at: "2026-06-18T00:00:00Z",
				after_id: 9,
				before: "cursor-2",
				entity_id: "7",
				entity_type: "user",
				limit: 25,
				user_id: 7,
			},
			signal,
		);

		expect(apiMock.get).toHaveBeenCalledWith(
			"/admin/audit-logs?limit=25&user_id=7&action=user_login&entity_type=user&entity_id=7&after=cursor-1&before=cursor-2&after_created_at=2026-06-18T00%3A00%3A00Z&after_id=9",
			{ signal },
		);
	});

	it("passes the audit export filters to the download helper", async () => {
		apiMock.downloadFile.mockResolvedValue(undefined);
		const { adminAuditService } = await import("./adminService");

		await adminAuditService.export({
			action: "config_update",
			after: "2026-06-18T00:00:00Z",
			before: "2026-06-19T00:00:00Z",
			entity_id: "3",
			entity_type: "system_config",
			user_id: 5,
		});

		expect(apiMock.downloadFile).toHaveBeenCalledWith(
			"/admin/audit-logs/export?user_id=5&action=config_update&entity_type=system_config&entity_id=3&after=2026-06-18T00%3A00%3A00Z&before=2026-06-19T00%3A00%3A00Z",
			expect.stringMatching(/audit\.csv$/),
		);
	});

	it("loads admin overview with and without an abort signal", async () => {
		const signal = new AbortController().signal;
		const overview = { services: [], summary: {}, trends: [] };
		apiMock.get.mockResolvedValue(overview);
		const { adminOverviewService } = await import("./adminService");

		await expect(adminOverviewService.get()).resolves.toEqual(overview);
		await expect(adminOverviewService.get(signal)).resolves.toEqual(overview);

		expect(apiMock.get).toHaveBeenNthCalledWith(1, "/admin/overview");
		expect(apiMock.get).toHaveBeenNthCalledWith(2, "/admin/overview", {
			signal,
		});
	});

	it("reads config schema, template variables and profile info without a signal", async () => {
		apiMock.get.mockResolvedValue([]);
		const { adminConfigService } = await import("./adminService");

		await adminConfigService.schema();
		await adminConfigService.schema(new AbortController().signal);

		expect(apiMock.get).toHaveBeenNthCalledWith(1, "/admin/config/schema");
		expect(apiMock.get).toHaveBeenNthCalledWith(2, "/admin/config/schema", {
			signal: expect.any(AbortSignal),
		});
	});

	it("encodes config keys for get and delete", async () => {
		apiMock.get.mockResolvedValue({ key: "mail/template name" });
		apiMock.deleteRequest.mockResolvedValue(undefined);
		const { adminConfigService } = await import("./adminService");

		await adminConfigService.get("mail/template name");
		await adminConfigService.get("mail/template name", undefined);
		await adminConfigService.delete("mail/template name");

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/admin/config/mail%2Ftemplate%20name",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/admin/config/mail%2Ftemplate%20name",
		);
		expect(apiMock.deleteRequest).toHaveBeenCalledWith(
			"/admin/config/mail%2Ftemplate%20name",
		);
	});

	it("trims a real test-email target address", async () => {
		apiMock.post.mockResolvedValue({ message: "sent", value: null });
		const { adminConfigService } = await import("./adminService");

		await adminConfigService.sendTestEmail("  admin@example.com  ");

		expect(apiMock.post).toHaveBeenCalledWith("/admin/config/mail/action", {
			action: "send_test_email",
			values: { target_email: "admin@example.com" },
		});
	});
});

describe("admin task service", () => {
	it("lists tasks with filters and signal and cleans up finished tasks", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue(emptyPage);
		apiMock.post.mockResolvedValue({ removed: 3 });
		const { adminTaskService } = await import("./adminService");
		const cleanup = {
			finished_before: "2026-06-18T00:00:00Z",
			kind: "mail_delivery" as const,
			status: "succeeded" as const,
		};

		await adminTaskService.list(
			{ after_id: 11, kind: "mail_delivery", limit: 15, status: "failed" },
			signal,
		);
		await expect(adminTaskService.cleanup(cleanup)).resolves.toEqual({
			removed: 3,
		});

		expect(apiMock.get).toHaveBeenCalledWith(
			"/admin/tasks?limit=15&kind=mail_delivery&status=failed&after_id=11",
			{ signal },
		);
		expect(apiMock.post).toHaveBeenCalledWith("/admin/tasks/cleanup", cleanup);
	});
});

describe("admin texture library service", () => {
	it("lists library textures with FTS query and rank cursor", async () => {
		apiMock.get.mockResolvedValue(emptyPage);
		const { adminTextureLibraryService } = await import("./adminService");

		await adminTextureLibraryService.listTextures({
			after_id: 9,
			after_rank: 1.5,
			after_updated_at: "2026-06-18T00:00:00Z",
			limit: 10,
			published: true,
			q: "blue skin",
			tag_ids: [],
		});

		expect(apiMock.get).toHaveBeenCalledWith(
			"/admin/texture-library/textures?limit=10&after_updated_at=2026-06-18T00%3A00%3A00Z&after_id=9&after_rank=1.5&q=blue+skin&published=true",
		);
	});

	it("reads texture metadata, reports and moderation defaults", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue({ uuid: "texture" });
		apiMock.post.mockResolvedValue({ id: 1 });
		const { adminTextureLibraryService } = await import("./adminService");

		await adminTextureLibraryService.getTexture(12);
		await adminTextureLibraryService.getTexture(12, signal);
		await adminTextureLibraryService.approveTexture(34);
		await adminTextureLibraryService.unpublishTexture(34);
		await adminTextureLibraryService.acceptReport(7);
		await adminTextureLibraryService.rejectReport(8);
		await adminTextureLibraryService.listReports();

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/admin/texture-library/textures/12",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/admin/texture-library/textures/12",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/admin/texture-library/reports",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			1,
			"/admin/texture-library/rounds/34/approve",
			{},
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			2,
			"/admin/texture-library/rounds/34/unpublish",
			{},
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			3,
			"/admin/texture-library/reports/7/accept",
			{},
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			4,
			"/admin/texture-library/reports/8/reject",
			{},
		);
	});
});

describe("admin Minecraft profile service", () => {
	it("lists, reads and unwraps profiles and textures", async () => {
		const signal = new AbortController().signal;
		const profile = {
			created_at: "2026-06-15T00:00:00Z",
			id: 7,
			name: "Steve",
			texture_model: "default",
			updated_at: "2026-06-15T00:00:00Z",
			uploadable_textures: "skin,cape",
			user_id: 1,
			uuid: "profile-uuid",
		};
		const page = {
			items: [profile],
			limit: 20,
			next_cursor: null,
			total: 1,
		};
		apiMock.get.mockResolvedValueOnce(emptyPage);
		apiMock.get.mockResolvedValueOnce(profile);
		apiMock.get.mockResolvedValueOnce([]);
		apiMock.get.mockResolvedValueOnce(page);
		apiMock.get.mockResolvedValueOnce(page);
		const { adminMinecraftProfileService } = await import("./adminService");

		await adminMinecraftProfileService.list({
			after_id: 7,
			limit: 20,
			name: "Ste",
			query: "steve",
			user_id: 1,
			uuid: "profile-uuid",
		});
		await adminMinecraftProfileService.get("profile-uuid", signal);
		await adminMinecraftProfileService.listTextures("profile-uuid", signal);
		await expect(
			adminMinecraftProfileService.listByUser(1, { after_id: 7, limit: 10 }),
		).resolves.toEqual([profile]);
		await expect(
			adminMinecraftProfileService.listByUserPage(1, { limit: 10 }, signal),
		).resolves.toEqual(page);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/admin/minecraft-profiles?limit=20&after_id=7&user_id=1&name=Ste&uuid=profile-uuid&query=steve",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/admin/minecraft-profiles/profile-uuid",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/admin/minecraft-profiles/profile-uuid/textures",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			4,
			"/admin/users/1/minecraft-profiles?limit=10&after_id=7",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			5,
			"/admin/users/1/minecraft-profiles?limit=10",
			{ signal },
		);
	});

	it("deletes profiles and individual profile textures", async () => {
		apiMock.deleteRequest.mockResolvedValue(undefined);
		const { adminMinecraftProfileService } = await import("./adminService");

		await adminMinecraftProfileService.delete("profile-uuid");
		await adminMinecraftProfileService.deleteTexture("profile-uuid", "skin");
		await adminMinecraftProfileService.deleteTexture("profile-uuid", "cape");

		expect(apiMock.deleteRequest).toHaveBeenNthCalledWith(
			1,
			"/admin/minecraft-profiles/profile-uuid",
		);
		expect(apiMock.deleteRequest).toHaveBeenNthCalledWith(
			2,
			"/admin/minecraft-profiles/profile-uuid/textures/skin",
		);
		expect(apiMock.deleteRequest).toHaveBeenNthCalledWith(
			3,
			"/admin/minecraft-profiles/profile-uuid/textures/cape",
		);
	});
});

describe("admin user, group and external auth services", () => {
	it("filters users by role and status and reads ban events with a signal", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue(emptyPage);
		const { adminUserService } = await import("./adminService");

		await adminUserService.list({
			keyword: "alex",
			limit: 5,
			role: "admin",
			status: "disabled",
		});
		await adminUserService.listBans({
			effective_only: false,
			scope: "texture",
			status: "revoked",
		});
		await adminUserService.listBanEvents(11, signal);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/admin/users?limit=5&keyword=alex&role=admin&status=disabled",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/admin/user-bans?scope=texture&status=revoked&effective_only=false",
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/admin/user-bans/11/events",
			{ signal },
		);
	});

	it("manages admin user groups end to end", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValueOnce([]);
		apiMock.get.mockResolvedValueOnce({ id: 2, name: "VIP" });
		apiMock.post.mockResolvedValue({ id: 2, name: "VIP" });
		apiMock.patch.mockResolvedValue({ id: 2, name: "VIP+" });
		apiMock.deleteRequest.mockResolvedValue({ removed: true });
		const { adminUserGroupService } = await import("./adminService");
		const create = { max_profiles: 3, max_textures: 10, name: "VIP" };

		await adminUserGroupService.list(signal);
		await adminUserGroupService.get(2);
		await adminUserGroupService.create(create);
		await adminUserGroupService.update(2, { name: "VIP+" });
		await adminUserGroupService.delete(2);

		expect(apiMock.get).toHaveBeenNthCalledWith(1, "/admin/user-groups", {
			signal,
		});
		expect(apiMock.get).toHaveBeenNthCalledWith(2, "/admin/user-groups/2");
		expect(apiMock.post).toHaveBeenCalledWith("/admin/user-groups", create);
		expect(apiMock.patch).toHaveBeenCalledWith("/admin/user-groups/2", {
			name: "VIP+",
		});
		expect(apiMock.deleteRequest).toHaveBeenCalledWith("/admin/user-groups/2");
	});

	it("manages external auth providers and forwards signals on reads", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValueOnce([]);
		apiMock.get.mockResolvedValueOnce(emptyPage);
		apiMock.get.mockResolvedValueOnce({ id: 3, display_name: "GitHub" });
		apiMock.post.mockResolvedValue({});
		apiMock.patch.mockResolvedValue({ id: 3, display_name: "GitHub" });
		apiMock.deleteRequest.mockResolvedValue(undefined);
		const { adminExternalAuthService } = await import("./adminService");
		const create = {
			client_id: "client-1",
			client_secret: "client-secret-1",
			display_name: "GitHub",
			provider_kind: "github" as const,
		};
		const testParams = {
			client_id: "client-1",
			client_secret: "client-secret-1",
			provider_kind: "github" as const,
		};

		await adminExternalAuthService.kinds(signal);
		await adminExternalAuthService.list(
			{ after_display_name: "Git", after_id: 3, limit: 10 },
			signal,
		);
		await adminExternalAuthService.get(3);
		await adminExternalAuthService.create(create);
		await adminExternalAuthService.update(3, { display_name: "GitHub" });
		await adminExternalAuthService.delete(3);
		await adminExternalAuthService.testParams(testParams);
		await adminExternalAuthService.test(3);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/admin/external-auth/provider-kinds",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/admin/external-auth/providers?limit=10&after_display_name=Git&after_id=3",
			{ signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/admin/external-auth/providers/3",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			1,
			"/admin/external-auth/providers",
			create,
		);
		expect(apiMock.patch).toHaveBeenCalledWith(
			"/admin/external-auth/providers/3",
			{ display_name: "GitHub" },
		);
		expect(apiMock.deleteRequest).toHaveBeenCalledWith(
			"/admin/external-auth/providers/3",
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			2,
			"/admin/external-auth/providers/test",
			testParams,
		);
		expect(apiMock.post).toHaveBeenNthCalledWith(
			3,
			"/admin/external-auth/providers/3/test",
		);
	});
});
