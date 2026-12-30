import { expect, type Page, test } from "@playwright/test";
import type {
	MinecraftWardrobeTextureMetadata,
	TextureReportInfo,
} from "@/types/api";
import {
	adminApiSession,
	apiGet,
	apiSession,
	approveLibraryTextureViaApi,
	createDedicatedUserSession,
	expectOk,
	submitLibraryReviewViaApi,
	uploadWardrobeTextureViaApi,
} from "./support/api";
import {
	createUniqueSkinPng,
	e2eBaseURL,
	STORAGE_STATE_FILES,
	uniqueName,
} from "./support/fixtures";

/**
 * Public landing pages skip the start-up `/auth/me` bootstrap (cached user in
 * storage keeps them instant), so a browser context seeded with only API
 * cookies must first visit a protected page to hydrate the cached account
 * before asserting signed-in public-shell behavior.
 */
async function hydrateCachedUser(page: Page, username: string) {
	await page.goto("/app/account");
	await expect(
		page.getByRole("button", { name: username, exact: true }),
	).toBeVisible();
}

async function seedPublishedTexture(prefix: string) {
	const publisher = await createDedicatedUserSession(e2eBaseURL(), prefix);
	const displayName = uniqueName(`${prefix}-skin`);
	const publisherApi = await apiSession(e2eBaseURL(), {
		storageState: publisher.stateFile,
	});
	try {
		const uploaded = await uploadWardrobeTextureViaApi(
			publisherApi,
			"skin",
			createUniqueSkinPng(),
			{ displayName, visibility: "public" },
		);
		const submitted = await submitLibraryReviewViaApi(
			publisherApi,
			uploaded.id,
		);
		expect(submitted.library_status).toBe("pending_review");
		const roundId = submitted.library_round_id;
		if (roundId == null) {
			throw new Error(
				"submitting a public texture did not open a review round",
			);
		}
		const admin = await adminApiSession(e2eBaseURL());
		try {
			const approved = await approveLibraryTextureViaApi(admin, roundId);
			expect(approved.library_status).toBe("published");
			expect(approved.name).toBe(displayName);
			expect(approved.uploader?.name).toBe(publisher.username);
			return { displayName, publisher, textureId: uploaded.id };
		} finally {
			await admin.dispose();
		}
	} finally {
		await publisherApi.dispose();
	}
}

test.describe("public texture library", () => {
	test("lets guests browse the catalog and detail, while reporting requires sign-in", async ({
		browser,
	}) => {
		const seeded = await seedPublishedTexture("pub");
		const context = await browser.newContext({
			locale: "en-US",
			storageState: { cookies: [], origins: [] },
		});
		const page = await context.newPage();
		try {
			await page.goto("/textures");
			await expect(page).toHaveURL(/\/textures$/);
			await expect(
				page.getByRole("heading", {
					exact: true,
					name: "Public texture library",
				}),
			).toBeVisible();
			await expect(
				page.getByText(
					"Discover skins and capes shared by other players, then copy them into your wardrobe and bind them to an identity.",
				),
			).toBeVisible();
			const loginLink = page.getByRole("link", { name: "Login / Register" });
			await expect(loginLink).toHaveAttribute(
				"href",
				"/app/login?next=%2Ftextures",
			);
			await expect(
				page.getByRole("button", { name: "Toggle theme" }),
			).toBeVisible();
			await expect(
				page.getByRole("button", { name: "Language" }),
			).toBeVisible();

			await page
				.getByPlaceholder("Search name, tag, or uploader")
				.fill(seeded.displayName);
			const card = page
				.getByRole("link")
				.filter({ hasText: seeded.displayName })
				.first();
			await expect(card).toBeVisible();
			await card.click();

			await expect(page).toHaveURL(
				new RegExp(`/textures/${seeded.textureId}$`),
			);
			const preview = page.getByTestId("public-texture-detail-preview");
			await expect(preview).toBeVisible();
			await expect(preview).toHaveAttribute(
				"data-player-name",
				seeded.displayName,
			);
			await expect(
				page.locator("main").getByText("Texture name", { exact: true }),
			).toBeVisible();
			await expect(
				page
					.locator("main")
					.getByText(seeded.displayName, { exact: true })
					.first(),
			).toBeVisible();
			await expect(page.getByText("Skin / default")).toBeVisible();
			await expect(page.getByText("Uploaded by")).toBeVisible();
			await expect(
				page.getByText(seeded.publisher.username, { exact: true }),
			).toBeVisible();
			await expect(page.getByText("No tags")).toBeVisible();
			await expect(
				page.getByRole("link", { name: "Back to public texture library" }),
			).toHaveAttribute("href", "/textures");

			// Reporting is a signed-in action: guests are sent to login with a
			// return target pointing back at the detail page.
			await page.getByRole("button", { name: "Report" }).click();
			await expect(page).toHaveURL(
				new RegExp(
					`/app/login\\?next=${encodeURIComponent(`/textures/${seeded.textureId}`)}$`,
				),
			);
		} finally {
			await context.close();
		}
	});

	test("lets a signed-in player copy a public texture into their wardrobe", async ({
		browser,
	}) => {
		const seeded = await seedPublishedTexture("pub");
		const copier = await createDedicatedUserSession(e2eBaseURL(), "cpr");
		const context = await browser.newContext({
			locale: "en-US",
			storageState: copier.stateFile,
		});
		const page = await context.newPage();
		const copierApi = await apiSession(e2eBaseURL(), {
			storageState: copier.stateFile,
		});
		try {
			// The public shell exposes the account menu instead of login and
			// hides the anonymous preference controls.
			await hydrateCachedUser(page, copier.username);
			await page.goto("/textures");
			await expect(
				page.getByRole("heading", {
					exact: true,
					name: "Public texture library",
				}),
			).toBeVisible();
			await expect(
				page.getByRole("link", { name: "Login / Register" }),
			).toHaveCount(0);
			await expect(
				page.getByRole("button", { name: copier.username }),
			).toBeVisible();
			await expect(
				page.getByRole("button", { name: "Toggle theme" }),
			).toHaveCount(0);

			await page.goto(`/textures/${seeded.textureId}`);
			await expect(
				page.getByTestId("public-texture-detail-preview"),
			).toBeVisible();
			await page.getByRole("button", { name: "Copy to wardrobe" }).click();

			const copyDialog = page.getByRole("dialog", {
				name: "Copy to wardrobe",
			});
			await expect(copyDialog).toBeVisible();
			const copyName = uniqueName("copied-skin");
			await copyDialog.getByLabel("Wardrobe name").fill(copyName);
			await copyDialog
				.getByRole("button", { name: "Copy", exact: true })
				.click();
			await expect(copyDialog).toBeHidden();
			await expect(
				page.getByText(`Copied ${copyName} to your wardrobe`),
			).toBeVisible();

			const wardrobe = expectOk<{ items: MinecraftWardrobeTextureMetadata[] }>(
				await apiGet<{ items: MinecraftWardrobeTextureMetadata[] }>(
					copierApi,
					"/api/v1/me/wardrobe/textures?limit=50",
				),
			);
			const copied = wardrobe.items.find(
				(item) => item.display_name === copyName,
			);
			expect(copied, "copy should exist in the copier's wardrobe").toBeTruthy();
			expect(copied?.library_status).toBe("private");
			expect(copied?.texture_type).toBe("skin");

			await page.goto("/app/account/wardrobe");
			await expect(
				page.getByRole("heading", { name: "Wardrobe", exact: true }),
			).toBeVisible();
			if (copied) {
				const card = page.getByTestId(`wardrobe-texture-card-${copied.id}`);
				await expect(card).toBeVisible();
				await expect(card).toContainText(copyName);
			}
		} finally {
			await copierApi.dispose();
			await context.close();
		}
	});

	test("records a signed-in report and surfaces it in the admin report queue", async ({
		browser,
	}) => {
		const seeded = await seedPublishedTexture("pub");
		const reporter = await createDedicatedUserSession(e2eBaseURL(), "rpr");
		const context = await browser.newContext({
			locale: "en-US",
			storageState: reporter.stateFile,
		});
		const page = await context.newPage();
		const admin = await adminApiSession(e2eBaseURL());
		let adminPageContext: Awaited<
			ReturnType<typeof browser.newContext>
		> | null = null;
		try {
			await hydrateCachedUser(page, reporter.username);
			await page.goto(`/textures/${seeded.textureId}`);
			await expect(
				page.getByTestId("public-texture-detail-preview"),
			).toBeVisible();
			await page.getByRole("button", { name: "Report" }).click();
			const reportDialog = page.getByRole("dialog", {
				name: "Report texture",
			});
			await expect(reportDialog).toBeVisible();
			await expect(
				reportDialog.getByText(
					`Tell administrators why ${seeded.displayName} should be reviewed.`,
				),
			).toBeVisible();
			await reportDialog.getByRole("combobox", { name: "Reason" }).click();
			await page.getByRole("option", { name: "Spam or duplicate" }).click();
			const message = uniqueName("report-note");
			await reportDialog.getByLabel("Additional context").fill(message);
			await reportDialog.getByRole("button", { name: "Submit report" }).click();
			await expect(reportDialog).toBeHidden();
			await expect(page.getByText("Report submitted")).toBeVisible();

			const reports = expectOk<{ items: TextureReportInfo[] }>(
				await apiGet<{ items: TextureReportInfo[] }>(
					admin,
					`/api/v1/admin/texture-library/reports?limit=50&texture_id=${seeded.textureId}`,
				),
			);
			const report = reports.items.find((item) => item.message === message);
			expect(report, "report should be persisted for the texture").toBeTruthy();
			expect(report?.reason).toBe("spam");
			expect(report?.status).toBe("pending");
			expect(report?.reporter?.name).toBe(reporter.username);

			adminPageContext = await browser.newContext({
				locale: "en-US",
				storageState: STORAGE_STATE_FILES.admin,
			});
			const adminPage = await adminPageContext.newPage();
			await adminPage.goto("/app/admin/texture-library/reports");
			await expect(
				adminPage.getByRole("heading", {
					exact: true,
					name: "Texture Reports",
				}),
			).toBeVisible();
			const row = adminPage
				.getByRole("row")
				.filter({ hasText: message })
				.first();
			await expect(row).toBeVisible();
			await expect(row.getByText(seeded.displayName)).toBeVisible();
			await expect(row.getByText("Spam or duplicate")).toBeVisible();
			await expect(row.getByText("Pending", { exact: true })).toBeVisible();
		} finally {
			await adminPageContext?.close();
			await admin.dispose();
			await context.close();
		}
	});
});
