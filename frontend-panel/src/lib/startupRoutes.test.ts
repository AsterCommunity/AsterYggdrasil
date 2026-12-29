import { describe, expect, it } from "vitest";
import {
	isPublicLandingPath,
	shouldSkipInitialAuthCheck,
} from "./startupRoutes";

describe("startup route checks", () => {
	it.each([
		"/",
		"/textures",
		"/textures/21",
		"/tos",
		"/privacy",
		"/app/login",
		"/app/login/",
		"/APP/REGISTER",
		"/app/activate",
		"/app/invite",
		"/app/reset-password",
		"/app/external-auth/confirm-email",
		"/app/init",
	])("skips the initial auth check on %s", (pathname) => {
		expect(shouldSkipInitialAuthCheck(pathname)).toBe(true);
	});

	it.each([
		"/app/account",
		"/app/admin",
		"/app/external-auth/link",
		"/texturesX",
		"/application",
	])("keeps the initial auth check on %s", (pathname) => {
		expect(shouldSkipInitialAuthCheck(pathname)).toBe(false);
	});

	it("separates public landing paths from auth entry paths", () => {
		expect(isPublicLandingPath("/")).toBe(true);
		expect(isPublicLandingPath("/textures/21")).toBe(true);
		expect(isPublicLandingPath("/tos")).toBe(true);
		expect(isPublicLandingPath("/privacy")).toBe(true);
		expect(isPublicLandingPath("/app/login")).toBe(false);
		expect(isPublicLandingPath("/app/account")).toBe(false);
	});
});
