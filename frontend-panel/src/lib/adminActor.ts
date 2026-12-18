import type { UserRole } from "@/types/api";

type RoleHolder = { role: UserRole } | null | undefined;

/**
 * Whether `actor` may change, disable, delete, sign out or ban `target`: the server's rule, for
 * offering only the actions it would accept. An administrator manages every account; an operator
 * ordinary users only.
 */
export function canAdminister(actor: RoleHolder, target: { role: UserRole }) {
	return (
		actor?.role === "admin" ||
		(actor?.role === "operator" && target.role === "user")
	);
}

/** Whether `actor` may change roles and operator permissions: administrators only. */
export function canAssignRights(actor: RoleHolder) {
	return actor?.role === "admin";
}
