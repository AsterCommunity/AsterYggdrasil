import { describe, expect, it } from "vitest";
import type { UserRole } from "@/types/api";
import { canAdminister, canAssignRights } from "./adminActor";

const ROLES: UserRole[] = ["admin", "operator", "user"];

describe("adminActor", () => {
	it("mirrors the server's rule: operators administer ordinary users only", () => {
		const table: Record<UserRole, Record<UserRole, boolean>> = {
			admin: { admin: true, operator: true, user: true },
			operator: { admin: false, operator: false, user: true },
			user: { admin: false, operator: false, user: false },
		};
		for (const actor of ROLES) {
			for (const target of ROLES) {
				expect(
					canAdminister({ role: actor }, { role: target }),
					`${actor} → ${target}`,
				).toBe(table[actor][target]);
			}
		}
		expect(canAdminister(null, { role: "user" })).toBe(false);
	});

	it("leaves roles and permissions to administrators", () => {
		expect(ROLES.filter((role) => canAssignRights({ role }))).toEqual([
			"admin",
		]);
	});
});
