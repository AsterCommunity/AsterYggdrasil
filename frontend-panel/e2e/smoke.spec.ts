import { expect, test } from "@playwright/test";
import { loginViaUi, logoutViaUi } from "./support/auth";
import { ADMIN } from "./support/fixtures";

// Smoke checks cover the guest-visible entry points, so they run without any
// seeded session even though the project provides one by default.
test.use({ storageState: { cookies: [], origins: [] } });

// Kept from the original smoke suite: the first-run entry points a brand-new
// instance depends on. Accounts and initialization come from the setup
// project; credentials live in `support/fixtures.ts` (env-overridable), not
// inline in this file.
async function ensureInitialized(page: import("@playwright/test").Page) {
	await page.goto("/app/init");
	const initialized = page.getByRole("heading", {
		name: "Setup already complete",
	});
	const username = page.getByRole("textbox", { name: "Username", exact: true });
	// Initialization status is fetched asynchronously. Wait for a terminal
	// state before deciding which branch to exercise.
	await expect(initialized.or(username)).toBeVisible();
	if (await initialized.isVisible()) {
		return;
	}
	await username.fill(ADMIN.username);
	await page.getByLabel("Email").fill(ADMIN.email);
	await page.getByLabel("Password", { exact: true }).fill(ADMIN.password);
	await page.getByLabel("Confirm password").fill(ADMIN.password);
	await page.getByRole("button", { name: "Create admin" }).click();
	await expect(page).toHaveURL(/\/app\/account$/);
	await logoutViaUi(page, ADMIN.username);
}

test("serves the public Yggdrasil entry screen", async ({ page, request }) => {
	await ensureInitialized(page);

	// Launchers given the bare site URL discover the API through this header,
	// with GET and with HEAD.
	for (const response of [await request.get("/"), await request.head("/")]) {
		expect(response.headers()["x-authlib-injector-api-location"]).toBe(
			"/api/yggdrasil/",
		);
	}

	await page.goto("/");
	await expect(page).toHaveURL(/\/$/);
	await expect(
		page.getByRole("heading", { name: /Your identity, your world/ }),
	).toBeVisible();
	await expect(
		page.getByRole("link", { name: "Login / Register" }),
	).toBeVisible();
	await expect(
		page.getByRole("heading", { name: "Your Identity", exact: true }),
	).toBeVisible();
	await expect(
		page.getByRole("heading", { name: "Your Appearance", exact: true }),
	).toBeVisible();
	await expect(
		page.getByRole("heading", { name: "Your Community", exact: true }),
	).toBeVisible();
});

test("shows login as a standalone route and protects account routes", async ({
	page,
}) => {
	await ensureInitialized(page);

	await page.goto("/app/login");
	await expect(page).toHaveURL(/\/app\/login$/);
	await expect(page.getByRole("heading", { name: "Login" })).toBeVisible();
	await expect(page.getByLabel("Email or username")).toBeVisible();
	await expect(page.getByLabel("Password", { exact: true })).toBeVisible();
	await page.getByRole("link", { name: "Register now" }).click();
	await expect(page).toHaveURL(/\/app\/register$/);
	await expect(
		page.getByRole("heading", { name: "Create account" }),
	).toBeVisible();
	await expect(page.getByLabel("Confirm password")).toBeVisible();
	await page.getByRole("link", { name: "Login" }).click();
	await expect(page).toHaveURL(/\/app\/login$/);

	// Signed-out deep links go to login with a return target.
	await page.goto("/app/account/wardrobe");
	await expect(page).toHaveURL(
		/\/app\/login\?next=%2Fapp%2Faccount%2Fwardrobe$/,
	);
});

test("keeps the public entry usable on mobile", async ({ page }) => {
	await ensureInitialized(page);

	await page.setViewportSize({ width: 390, height: 844 });
	await page.goto("/");

	await expect(
		page.getByRole("link", { name: "Login / Register" }).first(),
	).toBeVisible();
	await expect(
		page.getByRole("link", { name: /^Get started$/ }).first(),
	).toBeVisible();
	await expect(
		page.getByRole("heading", { name: "Your Identity", exact: true }),
	).toBeVisible();
	await expect(
		page.getByRole("heading", { name: "Your Appearance", exact: true }),
	).toBeVisible();
});

test("keeps app topbar compact across account and admin shells", async ({
	page,
}) => {
	await ensureInitialized(page);
	await loginViaUi(page, ADMIN.username, ADMIN.password);

	await page.setViewportSize({ width: 390, height: 844 });
	await expect(page).toHaveURL(/\/app\/account$/);
	await expect(page.getByRole("banner").getByRole("link")).toHaveCount(0);
	await expect(
		page.getByPlaceholder("Search players, UUIDs, sessions, or settings..."),
	).toHaveCount(0);
	await expect(page.getByText("⌘K")).toHaveCount(0);

	await page.setViewportSize({ width: 1440, height: 960 });
	await expect(
		page.getByPlaceholder("Search players, UUIDs, sessions, or settings..."),
	).toHaveCount(0);
	await expect(page.getByText("⌘K")).toHaveCount(0);

	await page.setViewportSize({ width: 390, height: 844 });
	await page.goto("/app/admin/settings");
	await expect(page).toHaveURL(/\/app\/admin\/settings$/);
	await expect(page.getByRole("banner").getByRole("link")).toBeVisible();
	await expect(
		page.getByPlaceholder("Search players, UUIDs, sessions, or settings..."),
	).toHaveCount(0);
	await expect(page.getByText("⌘K")).toHaveCount(0);

	await logoutViaUi(page, ADMIN.username);
});

test("keeps users logged out after reload once logout succeeds", async ({
	page,
}) => {
	await ensureInitialized(page);
	await loginViaUi(page, ADMIN.username, ADMIN.password);

	await logoutViaUi(page, ADMIN.username);
	await expect(page).toHaveURL(/\/$/);

	// Regression for issue #37: after a successful logout, a page reload must
	// not resurrect the session; protected routes stay inaccessible.
	await page.reload();
	await expect(
		page.getByRole("link", { name: "Login / Register" }),
	).toBeVisible();

	// Signed-out deep links go to login with a return target.
	await page.goto("/app/account/wardrobe");
	await expect(page).toHaveURL(
		/\/app\/login\?next=%2Fapp%2Faccount%2Fwardrobe$/,
	);
});
