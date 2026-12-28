import { expect, test } from "@playwright/test";
import { loginViaUi, logoutViaUi } from "./support/auth";
import { ADMIN, STORAGE_STATE_FILES } from "./support/fixtures";

test.describe("route guards", () => {
	test.use({ storageState: { cookies: [], origins: [] } });

	test("a signed-in user hitting /login sees the already-signed-in state", async ({
		page,
	}) => {
		// Real user flow: sign in once (cookies + local session marker), then
		// revisit the guest-only routes. Explicit empty storageState keeps the
		// starting point deterministic instead of racing the gate's hydration.
		await loginViaUi(page, ADMIN.username, ADMIN.password);
		await logoutViaUi(page, ADMIN.username);
		await loginViaUi(page, ADMIN.username, ADMIN.password);

		await page.goto("/app/login");
		await expect(
			page.getByRole("heading", { name: "Already signed in" }),
		).toBeVisible();
		const openWorkbench = page.getByRole("link", {
			name: "Open personal space",
		});
		await expect(openWorkbench).toHaveAttribute("href", "/app/account");

		await page.goto("/app/register");
		await expect(
			page.getByRole("heading", { name: "Already signed in" }),
		).toBeVisible();
	});

	test("guests keep login and register reachable without a session", async ({
		browser,
	}) => {
		const context = await browser.newContext({
			storageState: { cookies: [], origins: [] },
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/login");
			await expect(page).toHaveURL(/\/app\/login$/);
			await expect(
				page.getByRole("heading", { name: "Login", exact: true }),
			).toBeVisible();

			await page.goto("/app/register");
			await expect(
				page.getByRole("heading", { name: "Create account" }),
			).toBeVisible();
		} finally {
			await context.close();
		}
	});

	test("protected account routes send guests to login and back", async ({
		browser,
	}) => {
		const context = await browser.newContext({
			storageState: { cookies: [], origins: [] },
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/account/wardrobe?type=cape");
			await expect(page).toHaveURL(
				/\/app\/login\?next=%2Fapp%2Faccount%2Fwardrobe%3Ftype%3Dcape$/,
			);
		} finally {
			await context.close();
		}
	});

	test("a plain user gets the admin-required state instead of admin pages", async ({
		browser,
	}) => {
		const context = await browser.newContext({
			storageState: STORAGE_STATE_FILES.player,
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/admin");
			await expect(
				page.getByRole("heading", { name: "Admin access required" }),
			).toBeVisible();
			const backLink = page.getByRole("link", {
				name: "Back to personal space",
			});
			await expect(backLink).toHaveAttribute("href", "/app/account");

			await page.goto("/app/admin/users");
			await expect(
				page.getByRole("heading", { name: "Admin access required" }),
			).toBeVisible();
		} finally {
			await context.close();
		}
	});

	test("an operator scoped to users can open /admin/users but not settings", async ({
		browser,
	}) => {
		const context = await browser.newContext({
			storageState: STORAGE_STATE_FILES.operator,
		});
		const page = await context.newPage();
		try {
			await page.goto("/app/admin/users");
			await expect(
				page.getByRole("heading", { name: "User Management" }),
			).toBeVisible();
			await expect(page).toHaveURL(/\/app\/admin\/users$/);

			await page.goto("/app/admin/settings");
			await expect(
				page.getByRole("heading", { name: "Admin access required" }),
			).toBeVisible();
		} finally {
			await context.close();
		}
	});

	test("an initialized instance turns /init into the setup-complete state", async ({
		page,
	}) => {
		await page.goto("/app/init");
		await expect(
			page.getByRole("heading", { name: "Setup already complete" }),
		).toBeVisible();
		const toLogin = page.getByRole("link", { name: "Go to login" });
		await expect(toLogin).toHaveAttribute("href", "/app/login");
	});

	test("shows the public entry without any session", async ({ browser }) => {
		const context = await browser.newContext({
			storageState: { cookies: [], origins: [] },
		});
		const page = await context.newPage();
		try {
			await page.goto("/");
			await expect(page).toHaveURL(/\/$/);
			await expect(
				page.getByRole("heading", {
					name: "Your Minecraft identity and skin hub",
				}),
			).toBeVisible();
			await expect(
				page.getByRole("link", { name: "Login / Register" }),
			).toBeVisible();
		} finally {
			await context.close();
		}
	});

	test("old panel URLs and unknown paths fall back by their first segment", async ({
		browser,
	}) => {
		const context = await browser.newContext({
			storageState: STORAGE_STATE_FILES.player,
		});
		const page = await context.newPage();
		try {
			// No compatibility redirects: non-/app paths belong to the landing side.
			await page.goto("/account/wardrobe");
			await expect(page).toHaveURL(/\/$/);

			// Unknown app routes return to the app home.
			await page.goto("/app/definitely-not-a-page");
			await expect(page).toHaveURL(/\/app\/account$/);
		} finally {
			await context.close();
		}
	});
});
