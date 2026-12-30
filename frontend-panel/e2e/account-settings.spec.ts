import { type APIRequestContext, expect, test } from "@playwright/test";
import type {
	AuthUserInfo,
	MinecraftTextureTagInfo,
	MinecraftWardrobeTextureMetadata,
	YggdrasilProfilePage,
} from "@/types/api";
import {
	adminApiSession,
	apiGet,
	apiPost,
	apiSession,
	createDedicatedUserSession,
	createMinecraftProfileViaApi,
	csrfHeaders,
	expectOk,
	uploadWardrobeTextureViaApi,
} from "./support/api";
import {
	createUniqueSkinPng,
	e2eBaseURL,
	uniqueName,
	uniqueProfileName,
} from "./support/fixtures";

async function deleteTagBestEffort(admin: APIRequestContext, tagId: number) {
	const response = await admin.delete(
		`/api/v1/admin/texture-library/tags/${tagId}`,
		{ headers: await csrfHeaders(admin) },
	);
	expect([204, 404]).toContain(response.status());
}

async function listWardrobeTextures(api: APIRequestContext) {
	return expectOk<{ items: MinecraftWardrobeTextureMetadata[] }>(
		await apiGet<{ items: MinecraftWardrobeTextureMetadata[] }>(
			api,
			"/api/v1/me/wardrobe/textures?limit=50",
		),
	);
}

test.describe("account settings and wardrobe", () => {
	test("edits a wardrobe texture name and tags, then deletes it", async ({
		browser,
	}) => {
		const user = await createDedicatedUserSession(e2eBaseURL(), "wd");
		const admin = await adminApiSession(e2eBaseURL());
		const userApi = await apiSession(e2eBaseURL(), {
			storageState: user.stateFile,
		});
		const context = await browser.newContext({
			locale: "en-US",
			storageState: user.stateFile,
		});
		const page = await context.newPage();
		let tagId: number | null = null;
		try {
			const tagName = uniqueName("tag");
			const tag = expectOk<MinecraftTextureTagInfo>(
				await apiPost<MinecraftTextureTagInfo>(
					admin,
					"/api/v1/admin/texture-library/tags",
					{ color: "#336699", name: tagName },
				),
			);
			tagId = tag.id;

			const displayName = uniqueName("wardrobe-skin");
			const texture = await uploadWardrobeTextureViaApi(
				userApi,
				"skin",
				createUniqueSkinPng(),
				{ displayName },
			);

			await page.goto("/app/account/wardrobe");
			await expect(
				page.getByRole("heading", { name: "Wardrobe", exact: true }),
			).toBeVisible();
			const card = page.getByTestId(`wardrobe-texture-card-${texture.id}`);
			await expect(card).toBeVisible();
			await expect(card).toContainText(displayName);

			// Open the edit dialog from the selected texture's preview panel.
			await card.click();
			await page.getByRole("button", { name: "Edit", exact: true }).click();
			const editDialog = page.getByRole("dialog", { name: "Edit texture" });
			await expect(editDialog).toBeVisible();
			const updatedName = uniqueName("renamed-skin");
			await editDialog.getByLabel("Texture name").fill(updatedName);
			await editDialog.getByPlaceholder("Search tags").fill(tagName);
			const tagCheckbox = editDialog.getByRole("checkbox", { name: tagName });
			await expect(tagCheckbox).toBeVisible();
			await tagCheckbox.check();
			await editDialog
				.getByRole("button", { name: "Save", exact: true })
				.click();
			await expect(editDialog).toBeHidden();
			await expect(page.getByText("Texture updated")).toBeVisible();
			await expect(card).toContainText(updatedName);
			await expect(card).toContainText(tagName);

			const edited = (await listWardrobeTextures(userApi)).items.find(
				(item) => item.id === texture.id,
			);
			expect(edited?.display_name).toBe(updatedName);
			expect(edited?.tags.map((item) => item.id)).toContain(tag.id);

			await card.click();
			await page.getByRole("button", { name: "Delete", exact: true }).click();
			const deleteDialog = page.getByRole("dialog", {
				name: "Delete wardrobe texture",
			});
			await expect(deleteDialog).toBeVisible();
			await expect(
				deleteDialog.getByText(
					"Delete this Skin from your wardrobe. Any identity using it will be unbound.",
				),
			).toBeVisible();
			await deleteDialog
				.getByRole("button", { name: "Delete", exact: true })
				.click();
			await expect(deleteDialog).toBeHidden();
			await expect(
				page.getByText("Texture deleted from wardrobe"),
			).toBeVisible();
			await expect(card).toHaveCount(0);

			const remaining = await listWardrobeTextures(userApi);
			expect(remaining.items.some((item) => item.id === texture.id)).toBe(
				false,
			);
		} finally {
			if (tagId !== null) {
				await deleteTagBestEffort(admin, tagId);
			}
			await context.close();
			await userApi.dispose();
			await admin.dispose();
		}
	});

	test("renames and deletes a Minecraft profile with backend round-trip", async ({
		browser,
	}) => {
		const user = await createDedicatedUserSession(e2eBaseURL(), "prf");
		const userApi = await apiSession(e2eBaseURL(), {
			storageState: user.stateFile,
		});
		const context = await browser.newContext({
			locale: "en-US",
			storageState: user.stateFile,
		});
		const page = await context.newPage();
		try {
			const profile = await createMinecraftProfileViaApi(
				userApi,
				uniqueProfileName(),
			);
			const renamed = uniqueProfileName("rn");

			await page.goto("/app/account/profiles");
			await expect(
				page.getByRole("heading", { name: "Player identities" }),
			).toBeVisible();
			const card = page.getByTestId(`profile-card-${profile.id}`);
			await expect(card).toBeVisible();
			await expect(card).toContainText(profile.name);
			await card.getByRole("button").first().click();
			await expect(
				page.getByRole("heading", { name: profile.name, exact: true }),
			).toBeVisible();

			await page.getByRole("button", { name: "Rename", exact: true }).click();
			const renameDialog = page.getByRole("dialog", {
				name: "Rename identity",
			});
			await expect(renameDialog).toBeVisible();
			const renameInput = renameDialog.getByLabel("Player name");
			await expect(renameInput).toHaveValue(profile.name);
			await renameInput.fill(renamed);
			await renameDialog
				.getByRole("button", { name: "Save", exact: true })
				.click();
			await expect(renameDialog).toBeHidden();
			await expect(page.getByText("Identity renamed")).toBeVisible();
			await expect(card).toContainText(renamed);
			await expect(
				page.getByRole("heading", { name: renamed, exact: true }),
			).toBeVisible();

			const afterRename = expectOk<YggdrasilProfilePage>(
				await apiGet<YggdrasilProfilePage>(
					userApi,
					"/api/v1/me/minecraft-profiles?limit=50",
				),
			);
			expect(
				afterRename.items.some(
					(item) => item.id === profile.id && item.name === renamed,
				),
			).toBe(true);

			await page.getByTestId(`profile-delete-action-${profile.id}`).click();
			const deleteDialog = page.getByRole("dialog", {
				name: "Delete identity?",
			});
			await expect(deleteDialog).toBeVisible();
			await expect(
				deleteDialog.getByText(
					`This deletes ${renamed} and removes all texture bindings for that identity.`,
				),
			).toBeVisible();
			await deleteDialog
				.getByRole("button", { name: "Delete", exact: true })
				.click();
			await expect(deleteDialog).toBeHidden();
			await expect(page.getByText("Identity deleted")).toBeVisible();
			await expect(card).toHaveCount(0);

			const afterDelete = expectOk<YggdrasilProfilePage>(
				await apiGet<YggdrasilProfilePage>(
					userApi,
					"/api/v1/me/minecraft-profiles?limit=50",
				),
			);
			expect(afterDelete.items.some((item) => item.id === profile.id)).toBe(
				false,
			);
		} finally {
			await context.close();
			await userApi.dispose();
		}
	});

	test("saves the profile display name and shows security empty states", async ({
		browser,
	}) => {
		const user = await createDedicatedUserSession(e2eBaseURL(), "set");
		const userApi = await apiSession(e2eBaseURL(), {
			storageState: user.stateFile,
		});
		const context = await browser.newContext({
			locale: "en-US",
			storageState: user.stateFile,
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/account/settings");
			await expect(
				page.getByRole("heading", { name: "Account & security" }),
			).toBeVisible();
			await expect(
				page.getByRole("tab", { name: "Profile", exact: true }),
			).toBeVisible();

			const displayName = uniqueName("display");
			const displayInput = page.getByLabel("Display name");
			await expect(displayInput).toBeVisible();
			await displayInput.fill(displayName);
			await page.getByRole("button", { name: "Save", exact: true }).click();
			await expect(page.getByText("Profile saved")).toBeVisible();

			const me = expectOk<AuthUserInfo>(
				await apiGet<AuthUserInfo>(userApi, "/api/v1/auth/me"),
			);
			expect(me.profile.display_name).toBe(displayName);

			await page.reload();
			await expect(
				page.getByRole("heading", { name: "Account & security" }),
			).toBeVisible();
			await expect(
				page.getByRole("button", { name: displayName }),
			).toBeVisible();
			await expect(
				page
					.getByText(displayName, { exact: true })
					.filter({ visible: true })
					.first(),
			).toBeVisible();

			await page
				.getByRole("tab", { name: "Sign-in & security", exact: true })
				.click();
			await expect(
				page.getByRole("heading", { name: "Password", exact: true }),
			).toBeVisible();
			await expect(
				page.getByRole("heading", { name: "Email security" }),
			).toBeVisible();
			await expect(
				page.getByText(
					"This site does not send mail, so the address can't be changed here: the new address has to be confirmed by mail. Ask an administrator to change it.",
				),
			).toBeVisible();

			await page.getByRole("tab", { name: "Passkeys", exact: true }).click();
			await expect(
				page.getByRole("heading", { name: "Passkeys", exact: true }),
			).toBeVisible();
			await expect(page.getByText("No passkeys yet.")).toBeVisible();

			await page
				.getByRole("tab", { name: "Linked accounts", exact: true })
				.click();
			await expect(
				page.getByRole("heading", { name: "Linked identities" }),
			).toBeVisible();
			await expect(
				page.getByText("No external auth identities are linked."),
			).toBeVisible();
		} finally {
			await context.close();
			await userApi.dispose();
		}
	});

	test("persists theme and language preferences from the account menu", async ({
		browser,
	}) => {
		const user = await createDedicatedUserSession(e2eBaseURL(), "pref");
		const context = await browser.newContext({
			locale: "en-US",
			storageState: user.stateFile,
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/account/settings");
			await expect(
				page.getByRole("heading", { name: "Account & security" }),
			).toBeVisible();

			await page
				.getByRole("button", { name: user.username, exact: true })
				.click();
			await page.getByRole("button", { name: "Dark", exact: true }).click();
			await expect(page.locator("html")).toHaveClass(/dark/);

			await page.keyboard.press("Escape");
			await page
				.getByRole("button", { name: user.username, exact: true })
				.click();
			await page.getByRole("button", { name: "中文", exact: true }).click();
			await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
			await expect(
				page.getByRole("heading", { name: "账户与安全" }),
			).toBeVisible();

			await page.reload();
			await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
			await expect(page.locator("html")).toHaveClass(/dark/);
			await expect(
				page.getByRole("heading", { name: "账户与安全" }),
			).toBeVisible();
		} finally {
			await context.close();
		}
	});
});
