import { renderHook } from "@testing-library/react";
import { createElement, type ReactNode } from "react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import {
	adminReturnPathGuards,
	adminReturnToState,
	readAdminReturnTo,
	useAdminReturnTo,
} from "@/router/returnTo";
import { adminPaths } from "@/router/routePaths";

function adminState(returnTo: unknown) {
	return { returnTo };
}

describe("adminReturnPathGuards", () => {
	it("accepts the texture library origins and minecraft profile details", () => {
		const guard = adminReturnPathGuards.textureDetail;
		expect(guard(adminPaths.textureLibrary)).toBe(true);
		expect(guard(adminPaths.textureLibraryReviews)).toBe(true);
		expect(guard(adminPaths.textureLibraryReports)).toBe(true);
		expect(guard(adminPaths.textureLibraryTags)).toBe(true);
		expect(guard("/app/admin/minecraft-profiles/profile-1")).toBe(true);
		expect(guard(adminPaths.users)).toBe(false);
		expect(guard("/app/admin/minecraft-profiles")).toBe(false);
		expect(guard("/app/admin/minecraft-profiles/a/b")).toBe(false);
	});

	it("accepts the user and profile list origins for user details", () => {
		const guard = adminReturnPathGuards.userDetail;
		expect(guard(adminPaths.users)).toBe(true);
		expect(guard(adminPaths.minecraftProfiles)).toBe(true);
		expect(guard("/app/admin/minecraft-profiles/profile-1")).toBe(true);
		expect(guard("/app/admin/users/7")).toBe(false);
		expect(guard(adminPaths.settings)).toBe(false);
	});

	it("accepts user detail and profile list origins for minecraft profile details", () => {
		const guard = adminReturnPathGuards.minecraftProfileDetail;
		expect(guard(adminPaths.minecraftProfiles)).toBe(true);
		expect(guard("/app/admin/users/7")).toBe(true);
		expect(guard("/app/admin/users/7/extra")).toBe(false);
		expect(guard(adminPaths.overview)).toBe(false);
	});

	it("restricts editors and invitations to their parent lists", () => {
		expect(
			adminReturnPathGuards.externalAuthEditor(adminPaths.externalAuth),
		).toBe(true);
		expect(
			adminReturnPathGuards.externalAuthEditor(adminPaths.externalAuthNew),
		).toBe(false);
		expect(adminReturnPathGuards.userInvitations(adminPaths.users)).toBe(true);
		expect(
			adminReturnPathGuards.userInvitations(adminPaths.userInvitations),
		).toBe(false);
	});
});

describe("readAdminReturnTo", () => {
	const allowUsers = adminReturnPathGuards.userDetail;

	it("builds route state from pathname and search", () => {
		expect(
			adminReturnToState({
				pathname: "/app/admin/users",
				search: "?keyword=alex",
			}),
		).toEqual({ returnTo: "/app/admin/users?keyword=alex" });
		expect(
			adminReturnToState({ pathname: "/app/admin/users", search: "" }),
		).toEqual({ returnTo: "/app/admin/users" });
	});

	it("returns null for missing, malformed, or non-string state", () => {
		expect(readAdminReturnTo(null, allowUsers)).toBeNull();
		expect(readAdminReturnTo(undefined, allowUsers)).toBeNull();
		expect(readAdminReturnTo("state", allowUsers)).toBeNull();
		expect(readAdminReturnTo({}, allowUsers)).toBeNull();
		expect(readAdminReturnTo({ returnTo: 7 }, allowUsers)).toBeNull();
	});

	it("trims whitespace and preserves the query string", () => {
		expect(
			readAdminReturnTo(
				adminState("  /app/admin/users?keyword=alex  "),
				allowUsers,
			),
		).toBe("/app/admin/users?keyword=alex");
	});

	it("rejects non-admin targets, control characters and backslashes", () => {
		expect(
			readAdminReturnTo(adminState("/app/account"), allowUsers),
		).toBeNull();
		expect(readAdminReturnTo(adminState("/app/admin"), allowUsers)).toBeNull();
		expect(readAdminReturnTo(adminState("/other"), allowUsers)).toBeNull();
		expect(
			readAdminReturnTo(adminState("/app/admin/users\\evil"), allowUsers),
		).toBeNull();
		expect(
			readAdminReturnTo(adminState("/app/admin/users\nnext"), allowUsers),
		).toBeNull();
		expect(
			readAdminReturnTo(adminState("/app/admin/users\rnext"), allowUsers),
		).toBeNull();
	});

	it("rejects paths outside the allow guard", () => {
		expect(
			readAdminReturnTo(adminState(adminPaths.settings), allowUsers),
		).toBeNull();
	});

	it("normalizes dot segments before checking the guard", () => {
		expect(
			readAdminReturnTo(
				adminState("/app/admin/settings/../users?keyword=alex"),
				allowUsers,
			),
		).toBe("/app/admin/users?keyword=alex");
	});

	it("drops the hash fragment from the returned target", () => {
		expect(
			readAdminReturnTo(
				adminState("/app/admin/users?keyword=alex#top"),
				allowUsers,
			),
		).toBe("/app/admin/users?keyword=alex");
	});
});

describe("useAdminReturnTo", () => {
	it("returns the accepted target and pathname from route state", () => {
		const wrapper = ({ children }: { children: ReactNode }) =>
			createElement(
				MemoryRouter,
				{
					initialEntries: [
						{
							pathname: "/app/admin/users/7",
							state: { returnTo: "/app/admin/users?keyword=alex" },
						},
					],
				},
				children,
			);
		const { result } = renderHook(
			() =>
				useAdminReturnTo({
					allowPath: adminReturnPathGuards.userDetail,
					fallback: "/app/admin/users",
				}),
			{ wrapper },
		);

		expect(result.current).toEqual({
			backPath: "/app/admin/users?keyword=alex",
			returnPathname: "/app/admin/users",
			returnTo: "/app/admin/users?keyword=alex",
		});
	});

	it("falls back when the route has no valid admin return state", () => {
		const wrapper = ({ children }: { children: ReactNode }) =>
			createElement(
				MemoryRouter,
				{ initialEntries: ["/app/admin/users/7"] },
				children,
			);
		const { result } = renderHook(
			() =>
				useAdminReturnTo({
					allowPath: adminReturnPathGuards.userDetail,
					fallback: "/app/admin/users",
				}),
			{ wrapper },
		);

		expect(result.current).toEqual({
			backPath: "/app/admin/users",
			returnPathname: null,
			returnTo: null,
		});
	});
});
