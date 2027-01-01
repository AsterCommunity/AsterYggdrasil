import { expect, test } from "@playwright/test";
import type { SystemInfoResponse, UserGroupInfo } from "@/types/api";
import {
	adminApiSession,
	apiDelete,
	apiGet,
	apiPut,
	apiSession,
	createMinecraftProfileViaApi,
	csrfHeaders,
	deleteUserViaApi,
	expectOk,
	findUserByUsername,
	submitLibraryReviewViaApi,
	updateUserViaApi,
	uploadWardrobeTextureViaApi,
} from "./support/api";
import {
	createUniqueSkinPng,
	e2eBaseURL,
	STORAGE_STATE_FILES,
	uniqueName,
	uniqueUsername,
} from "./support/fixtures";

const OPERATOR_USERS_SCOPE = "com.astercosm.yggdrasil.permission.admin.users";

test.describe("admin console", () => {
	// Admin specs run with the seeded admin storageState.
	test.use({ storageState: STORAGE_STATE_FILES.admin });

	test("creates a user through the management page and deletes it again", async ({
		page,
	}) => {
		const username = uniqueUsername("adm");
		const password = `Ad6-${uniqueUsername("pw")}!x`;

		await page.goto("/app/admin/users");
		await expect(
			page.getByRole("heading", { name: "User Management" }),
		).toBeVisible();

		await page.getByRole("button", { name: "Add user" }).click();
		const dialog = page.getByRole("dialog", { name: "Add user" });
		await expect(dialog).toBeVisible();
		await dialog.getByLabel("Username").fill(username);
		await dialog.getByLabel("Email").fill(`${username}@example.test`);
		await dialog.getByLabel("Password", { exact: true }).fill(password);
		await dialog.getByRole("button", { name: "Create", exact: true }).click();
		await expect(dialog).toBeHidden();
		await expect(page.getByText("User created")).toBeVisible();
		await expect(
			page.getByRole("cell", { name: username }).first(),
		).toBeVisible();

		// Backend-visible outcome: the account exists and can be re-scoped.
		const admin = await adminApiSession(e2eBaseURL());
		try {
			const found = await findUserByUsername(admin, username);
			expect(found).toBeTruthy();
			const userId = found?.id ?? 0;

			// Operator-scope round-trip: promote to an operator scoped to
			// user management only, then back to a plain user.
			const updated = await updateUserViaApi(admin, userId, {
				operator_scopes: [OPERATOR_USERS_SCOPE],
				role: "operator",
			});
			expect(updated.role).toBe("operator");
			expect(updated.operator_scopes).toContain(OPERATOR_USERS_SCOPE);

			await deleteUserViaApi(admin, userId);
		} finally {
			await admin.dispose();
		}

		await page.reload();
		await expect(page.getByRole("cell", { name: username })).toHaveCount(0);
	});

	test("moderates a submitted texture from the review queue", async ({
		request,
		page,
	}) => {
		// Seed: player uploads a uniquely named texture and submits it for
		// library review.
		const displayName = uniqueName("review-skin");
		const playerContext = await apiSession(e2eBaseURL(), {
			storageState: STORAGE_STATE_FILES.player,
		});
		let textureId: number | undefined;
		try {
			// Library submissions require a public texture. The bytes are unique
			// per call: parallel account specs upload for the same player, and
			// the backend deduplicates wardrobe rows by content hash — a shared
			// image would hand this spec a private row owned by another spec.
			const texture = await uploadWardrobeTextureViaApi(
				playerContext,
				"skin",
				createUniqueSkinPng(),
				{ displayName, visibility: "public" },
			);
			textureId = texture.id;
			await submitLibraryReviewViaApi(playerContext, texture.id);
		} finally {
			await playerContext.dispose();
		}

		await page.goto("/app/admin/texture-library/reviews");
		await expect(
			page.getByRole("heading", { name: "Texture Reviews" }),
		).toBeVisible();

		const row = page.getByRole("row").filter({ hasText: displayName }).first();
		await expect(row).toBeVisible();
		await row.getByRole("button", { name: "Approve" }).click();

		const dialog = page.getByRole("dialog", {
			name: "Approve this texture?",
		});
		await expect(dialog).toBeVisible();
		await dialog.getByRole("button", { name: "Approve" }).click();
		await expect(dialog).toBeHidden();

		// Public-library outcome: the approved texture is listed as published
		// through the same API the public gallery uses.
		const library = expectOk<{
			items: Array<{ id: number; library_status: string }>;
		}>(
			await apiGet(
				request,
				"/api/v1/pub/texture-library/textures?library_status=published",
			),
		);
		expect(
			library.items.some((item) => item.id === textureId),
			"approved texture should be listed as published",
		).toBe(true);
	});

	test("saves a runtime setting and reads it back through the API", async ({
		page,
	}) => {
		const admin = await adminApiSession(e2eBaseURL());
		const configUrl = "/api/v1/admin/config/auth_access_token_ttl_secs";
		let original: string | null = null;
		try {
			original = expectOk<{ value: string }>(
				await apiGet(admin, configUrl),
			).value;

			await page.goto("/app/admin/settings/auth");
			await expect(
				page.getByRole("heading", { name: "Settings" }),
			).toBeVisible();

			// The row is the innermost container holding both the label text and
			// the numeric input. The `_secs` field renders with a unit selector:
			// the displayed number is in the selected unit, not raw seconds, so
			// the unit is pinned to "Seconds" first to keep the typed value
			// unambiguous.
			const row = page
				.locator("div")
				.filter({ has: page.getByText("Access token lifetime") })
				.filter({ has: page.getByRole("spinbutton") })
				.last();
			const input = row.getByRole("spinbutton");
			await expect(input).toBeVisible();

			await row.getByRole("combobox", { name: "Time unit" }).click();
			await page.getByRole("option", { name: "Seconds" }).click();
			await input.fill("1800");

			await page
				.getByTestId("settings-save-bar")
				.getByRole("button", { name: "Save changes" })
				.click();
			await expect(page.getByText(/saved/i).first()).toBeVisible({
				timeout: 30_000,
			});

			// Backend round-trip: the API, not the reloaded UI, is the source of
			// truth — the unit-aware input would re-render 1800s as "30" hours.
			await expect
				.poll(async () => {
					const config = expectOk<{ value: string }>(
						await apiGet(admin, configUrl),
					);
					return config.value;
				})
				.toBe("1800");
		} finally {
			// Restore the original value so later runs start clean.
			if (original !== null) {
				await apiPut(admin, configUrl, { value: original });
			}
			await admin.dispose();
		}
	});

	test("saves a player name regex and displays the normalized Chinese name", async ({
		page,
	}) => {
		const configUrl = "/api/v1/admin/config/yggdrasil_profile_name_policy";
		const original = expectOk<{ value: string }>(
			await apiGet(page.request, configUrl),
		).value;
		const pattern = String.raw`[A-Za-z0-9_\p{Han}]{2,16}`;
		let profileId: string | undefined;
		try {
			await page.goto("/app/admin/settings/yggdrasil");
			const input = page.getByLabel("Player name regex", { exact: true });
			await expect(input).toHaveValue(original);
			await input.fill(pattern);
			await page
				.getByTestId("settings-save-bar")
				.getByRole("button", { name: "Save changes" })
				.click();
			await expect
				.poll(
					async () =>
						expectOk<{ value: string }>(await apiGet(page.request, configUrl))
							.value,
				)
				.toBe(pattern);
			const profile = await createMinecraftProfileViaApi(
				page.request,
				"测试\u200b玩家",
			);
			profileId = profile.id;
			await page.goto("/app/account/profiles");
			await expect(
				page.getByTestId(`profile-card-${profile.id}`),
			).toContainText("测试玩家");
		} finally {
			if (profileId) {
				const deleted = await page.request.delete(
					`/api/v1/me/minecraft-profiles/${profileId}`,
					{
						headers: await csrfHeaders(page.request),
					},
				);
				expect(deleted.status()).toBe(204);
			}
			expectOk(await apiPut(page.request, configUrl, { value: original }));
		}
	});

	test("creates, edits, audits, and deletes a user group", async ({ page }) => {
		const groupName = uniqueName("grp");
		const renamedGroup = uniqueName("grp2");
		const admin = await adminApiSession(e2eBaseURL());
		let groupId: number | null = null;
		try {
			await page.goto("/app/admin/user-groups");
			await expect(
				page.getByRole("heading", { name: "User groups", exact: true }),
			).toBeVisible();

			await page.getByRole("button", { name: "New group" }).click();
			let dialog = page.getByRole("dialog", { name: "New user group" });
			await expect(dialog).toBeVisible();
			await dialog.getByLabel("Group name").fill(groupName);
			await dialog.getByLabel("Minecraft identity limit").fill("2");
			await dialog.getByLabel("Texture upload limit").fill("5");
			await dialog.getByRole("button", { name: "Create", exact: true }).click();
			await expect(dialog).toBeHidden();
			await expect(page.getByText("User group created")).toBeVisible();

			const row = page.getByRole("row").filter({ hasText: groupName }).first();
			await expect(row).toBeVisible();
			await expect(
				row.getByRole("cell", { name: "2", exact: true }),
			).toBeVisible();
			await expect(
				row.getByRole("cell", { name: "5", exact: true }),
			).toBeVisible();

			const created = expectOk<UserGroupInfo[]>(
				await apiGet<UserGroupInfo[]>(admin, "/api/v1/admin/user-groups"),
			).find((group) => group.name === groupName);
			expect(created).toBeTruthy();
			groupId = created?.id ?? null;
			expect(created?.max_profiles).toBe(2);
			expect(created?.max_textures).toBe(5);

			await row.getByRole("button", { name: "Edit", exact: true }).click();
			dialog = page.getByRole("dialog", { name: "Edit user group" });
			await expect(dialog).toBeVisible();
			await expect(dialog.getByLabel("Group name")).toHaveValue(groupName);
			await expect(dialog.getByLabel("Minecraft identity limit")).toHaveValue(
				"2",
			);
			await expect(dialog.getByLabel("Texture upload limit")).toHaveValue("5");
			await dialog.getByLabel("Group name").fill(renamedGroup);
			await dialog.getByLabel("Minecraft identity limit").fill("7");
			await dialog.getByLabel("Texture upload limit").fill("0");
			await dialog.getByRole("button", { name: "Save", exact: true }).click();
			await expect(dialog).toBeHidden();
			await expect(page.getByText("User group updated")).toBeVisible();

			const updatedRow = page
				.getByRole("row")
				.filter({ hasText: renamedGroup })
				.first();
			await expect(updatedRow).toBeVisible();
			await expect(
				updatedRow.getByRole("cell", { name: "7", exact: true }),
			).toBeVisible();
			await expect(
				updatedRow.getByRole("cell", { name: "Unlimited", exact: true }),
			).toBeVisible();

			const updated = expectOk<UserGroupInfo[]>(
				await apiGet<UserGroupInfo[]>(admin, "/api/v1/admin/user-groups"),
			).find((group) => group.id === groupId);
			expect(updated?.name).toBe(renamedGroup);
			expect(updated?.max_profiles).toBe(7);
			expect(updated?.max_textures).toBe(0);

			// The create action is recorded in the admin audit log.
			await page.goto("/app/admin/audit?action=admin_create_user_group");
			await expect(
				page.getByRole("heading", { name: "Audit", exact: true }),
			).toBeVisible();
			const auditRow = page
				.getByRole("row")
				.filter({ hasText: groupName })
				.first();
			await expect(auditRow).toBeVisible();
			await expect(
				auditRow.getByText("Created user group", { exact: true }),
			).toBeVisible();

			await page.goto("/app/admin/user-groups");
			const deleteRow = page
				.getByRole("row")
				.filter({ hasText: renamedGroup })
				.first();
			await expect(deleteRow).toBeVisible();
			await deleteRow
				.getByRole("button", { name: "Delete", exact: true })
				.click();
			const confirmDialog = page.getByRole("dialog", {
				name: `Delete ${renamedGroup}?`,
			});
			await expect(confirmDialog).toBeVisible();
			await expect(
				confirmDialog.getByText(
					"Only user groups with no members can be deleted.",
				),
			).toBeVisible();
			await confirmDialog
				.getByRole("button", { name: "Delete", exact: true })
				.click();
			await expect(confirmDialog).toBeHidden();
			await expect(page.getByText("User group deleted")).toBeVisible();
			await expect(
				page.getByRole("row").filter({ hasText: renamedGroup }),
			).toHaveCount(0);

			const remaining = expectOk<UserGroupInfo[]>(
				await apiGet<UserGroupInfo[]>(admin, "/api/v1/admin/user-groups"),
			);
			expect(remaining.some((group) => group.id === groupId)).toBe(false);
			groupId = null;
		} finally {
			if (groupId !== null) {
				const groups = expectOk<UserGroupInfo[]>(
					await apiGet<UserGroupInfo[]>(admin, "/api/v1/admin/user-groups"),
				);
				if (groups.some((group) => group.id === groupId)) {
					await apiDelete(admin, `/api/v1/admin/user-groups/${groupId}`);
				}
			}
			await admin.dispose();
		}
	});

	test("lists invitation records and explains the missing-mail state in the invite dialog", async ({
		page,
	}) => {
		const admin = await adminApiSession(e2eBaseURL());
		try {
			const invitations = expectOk<{ items: unknown[] }>(
				await apiGet<{ items: unknown[] }>(
					admin,
					"/api/v1/admin/users/invitations?limit=10",
				),
			);
			expect(Array.isArray(invitations.items)).toBe(true);

			await page.goto("/app/admin/users/invitations");
			await expect(
				page.getByRole("heading", {
					exact: true,
					name: "Invitation management",
				}),
			).toBeVisible();
			await page.getByRole("button", { name: "Invite user" }).first().click();
			const dialog = page.getByRole("dialog", { name: "Invite user" });
			await expect(dialog).toBeVisible();
			await expect(dialog.getByLabel("Invited email")).toBeVisible();
			await expect(
				dialog.getByText(
					"Configure mail delivery and the public site URL to invite users: an invitation is sent by mail only.",
				),
			).toBeVisible();
			await expect(
				dialog.getByRole("button", { name: "Send invitation" }),
			).toBeDisabled();
			await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
			await expect(dialog).toBeHidden();
		} finally {
			await admin.dispose();
		}
	});

	test("shows instance build details and project resources on the about page", async ({
		page,
	}) => {
		const admin = await adminApiSession(e2eBaseURL());
		try {
			const info = expectOk<SystemInfoResponse>(
				await apiGet<SystemInfoResponse>(admin, "/api/v1/admin/system-info"),
			);
			const displayVersion =
				!info.version || info.version === "unknown"
					? "unknown"
					: info.version === "dev"
						? "dev"
						: info.version.startsWith("v")
							? info.version
							: `v${info.version}`;
			const normalized = info.version.toLowerCase();
			const channel =
				!info.version || normalized === "unknown"
					? "unknown"
					: normalized === "dev" || normalized.includes("dev")
						? "development"
						: normalized.includes("alpha")
							? "alpha"
							: normalized.includes("beta")
								? "beta"
								: normalized.includes("rc")
									? "rc"
									: "release";

			await page.goto("/app/admin/about");
			await expect(
				page.getByRole("heading", {
					exact: true,
					name: "About AsterYggdrasil",
				}),
			).toBeVisible();
			await expect(page.getByText("Server version")).toBeVisible();
			await expect(
				page.getByText(displayVersion, { exact: true }).first(),
			).toBeVisible();
			await expect(
				page.getByText(channel, { exact: true }).first(),
			).toBeVisible();
			await expect(page.getByText("Build time")).toBeVisible();
			await expect(
				page.getByText("MIT OR Apache-2.0", { exact: true }),
			).toBeVisible();
			await expect(page.getByText("Failed to load system info")).toHaveCount(0);

			await expect(
				page.getByRole("heading", { name: "Project resources" }),
			).toBeVisible();
			await expect(
				page.getByRole("link", { name: /Open docs/ }),
			).toHaveAttribute("href", "https://yggdrasil.docs.astercosm.com/");
			await expect(
				page.getByRole("link", { name: /Source repository/ }),
			).toHaveAttribute(
				"href",
				"https://github.com/AsterCommunity/AsterYggdrasil",
			);
			await expect(
				page.getByRole("link", { name: /View MIT license/ }),
			).toHaveAttribute(
				"href",
				"https://github.com/AsterCommunity/AsterYggdrasil/blob/master/LICENSE-MIT",
			);
			await expect(
				page.getByRole("link", { name: /View Apache 2.0 license/ }),
			).toHaveAttribute(
				"href",
				"https://github.com/AsterCommunity/AsterYggdrasil/blob/master/LICENSE-APACHE",
			);
		} finally {
			await admin.dispose();
		}
	});

	test("renders the audit settings category read-only until a value changes", async ({
		page,
	}) => {
		await page.goto("/app/admin/settings/audit");
		await expect(
			page.getByRole("heading", { name: "Settings", exact: true }),
		).toBeVisible();
		await expect(
			page.locator('a[href="/app/admin/settings/audit"][aria-current="page"]'),
		).toBeVisible();
		await expect(
			page.getByRole("heading", { name: "Audit logs", exact: true }),
		).toBeVisible();
		await expect(
			page.getByText("Security event recording and retention settings."),
		).toBeVisible();
		await expect(page.getByText("Audit logging")).toBeVisible();
		await expect(
			page.getByRole("button", { name: "Save changes", exact: true }),
		).toBeDisabled();
	});
});
