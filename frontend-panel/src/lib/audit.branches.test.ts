import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import {
	formatAuditAction,
	formatAuditDetail,
	formatAuditEntityType,
	formatAuditSummary,
	formatAuditTarget,
	formatAuditTargetType,
	getAuditActionBadgeClass,
	isAuditEntityType,
} from "@/lib/audit";
import { createAuditEntry } from "@/test/fixtures";

const translations: Record<string, string> = {
	"admin.audit.action.user_login": "Signed in",
	"admin.audit.action.passkey_ops": "Passkey operation",
	"admin.audit.entity.user": "User",
	"admin.audit.entity.passkey": "Passkey",
	"admin.audit.presentation.greeting": "Hello {{name}}, {{missing}}",
	"admin.audit.presentation.action_alias": "Presentation {{name}}",
	"admin.audit.presentation.static": "Static message",
	"admin.audit.presentation.messy": "{{missing}}, {{missing2}}",
	"admin.audit.presentation.spaces": "A {{missing}} , B",
	"admin.audit.presentation.commas": "A , , B",
	"admin.audit.presentation.custom_target": "Target {{name}}",
};

const t = ((key: string | string[], options?: Record<string, unknown>) => {
	const resolvedKey = Array.isArray(key) ? (key[0] ?? "") : key;
	const template = translations[resolvedKey];
	if (template === undefined) {
		const fallback = options?.defaultValue;
		return typeof fallback === "string" ? fallback : resolvedKey;
	}
	if (!options) return template;
	return template.replace(/\{\{\s*([\w.]+)\s*\}\}/g, (match, name: string) =>
		Object.hasOwn(options, name) ? String(options[name]) : match,
	);
}) as unknown as TFunction;

describe("audit helper fallbacks", () => {
	it("validates audit entity type filter values", () => {
		expect(isAuditEntityType("user")).toBe(true);
		expect(isAuditEntityType("minecraft_texture")).toBe(true);
		expect(isAuditEntityType("unknown_entity")).toBe(false);
		expect(isAuditEntityType("User")).toBe(false);
		expect(isAuditEntityType("")).toBe(false);
	});

	it("humanizes unknown actions and entities", () => {
		expect(formatAuditAction(t, "admin-create_custom")).toBe(
			"Admin create custom",
		);
		expect(formatAuditAction(t, "___")).toBe("___");
		expect(formatAuditAction(t, "user_login")).toBe("Signed in");
		expect(formatAuditEntityType(t, "custom-entity_type")).toBe(
			"Custom entity type",
		);
		expect(formatAuditEntityType(t, "___")).toBe("___");
		expect(formatAuditEntityType(t, "passkey")).toBe("Passkey");
	});

	it("renders a placeholder for missing entity types", () => {
		expect(formatAuditEntityType(t, null)).toBe("---");
		expect(formatAuditEntityType(t, undefined)).toBe("---");
		expect(formatAuditEntityType(t, "")).toBe("---");
	});

	it("formats summaries from action labels and presentation templates", () => {
		expect(
			formatAuditSummary(t, { action: "user_login", presentation: null }),
		).toBe("Signed in");
		expect(
			formatAuditSummary(t, {
				action: "user_login",
				presentation: { summary: { code: "user_login" } },
			}),
		).toBe("Signed in");
		expect(
			formatAuditSummary(t, {
				action: "unknown",
				presentation: {
					summary: { code: "greeting", params: { name: "Alice" } },
				},
			}),
		).toBe("Hello Alice");
		expect(
			formatAuditSummary(t, {
				action: "unknown",
				presentation: {
					summary: {
						code: "static",
						params: [] as unknown as Record<string, unknown>,
					},
				},
			}),
		).toBe("Static message");
		expect(
			formatAuditSummary(t, {
				action: "user_login",
				presentation: { summary: { code: "unknown_code" } },
			}),
		).toBe("Signed in");
	});

	it("cleans unresolved placeholders and repeated punctuation", () => {
		const detail = (code: string) =>
			formatAuditDetail(t, {
				action: "unknown",
				presentation: { detail: { code } },
			});

		expect(detail("messy")).toBe("");
		expect(detail("spaces")).toBe("A B");
		expect(detail("commas")).toBe("A, B");
	});

	it("formats details from presentation, action and entity translations", () => {
		expect(
			formatAuditDetail(t, { action: "unknown", presentation: null }),
		).toBeUndefined();
		expect(
			formatAuditDetail(t, {
				action: "unknown",
				presentation: { detail: { code: "user_login" } },
			}),
		).toBe("Signed in");
		expect(
			formatAuditDetail(t, {
				action: "unknown",
				presentation: { detail: { code: "user" } },
			}),
		).toBe("User");
		expect(
			formatAuditDetail(t, {
				action: "unknown",
				presentation: { detail: { code: "missing_code" } },
			}),
		).toBeUndefined();
	});

	it("builds target fallback labels from name, type and id", () => {
		expect(
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_id: 5,
					entity_name: "Bob",
					entity_type: "user",
				}),
			),
		).toBe("Bob · User · #5");
		expect(
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_id: 0,
					entity_name: null,
					entity_type: "user",
				}),
			),
		).toBe("User · #0");
		expect(
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_id: null,
					entity_name: null,
					entity_type: null as never,
				}),
			),
		).toBe("---");
		expect(
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_id: 5,
					entity_name: "Bob",
					entity_type: "user",
					presentation: {
						target: { code: "unknown_target" },
					},
				}),
			),
		).toBe("Bob · User · #5");
	});

	it("resolves target names, ids and array parameters from presentation", () => {
		const target = (params: Record<string, unknown>) =>
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_type: "user",
					presentation: { target: { code: "user", params } },
				}),
			);

		expect(target({ id: 5, name: "Alice" })).toBe("Alice · User");
		expect(target({ id: 5 })).toBe("User #5");
		expect(target({ id: true })).toBe("User #true");
		expect(target({ id: 7, name: ["A", "B"] })).toBe("A, B · User");
		expect(target({ id: 7, name: ["A", 1, null] })).toBe("A, 1, null · User");
		expect(target({ id: 7, name: [] })).toBe("User #7");
		expect(target({ id: [7], name: { nested: true } })).toBe("User #7");
		expect(
			formatAuditTarget(
				t,
				createAuditEntry({
					entity_type: "user",
					presentation: {
						target: { code: "custom_target", params: { name: "X" } },
					},
				}),
			),
		).toBe("Target X");
	});

	it("resolves target types from the presentation target code else the entity", () => {
		expect(
			formatAuditTargetType(t, {
				entity_type: "passkey",
				presentation: { target: { code: "user" } },
			}),
		).toBe("User");
		expect(
			formatAuditTargetType(t, {
				entity_type: "passkey",
				presentation: { target: { code: "missing_target" } },
			}),
		).toBe("Passkey");
		expect(
			formatAuditTargetType(t, { entity_type: "passkey", presentation: null }),
		).toBe("Passkey");
		expect(
			formatAuditTargetType(t, {
				entity_type: null as never,
				presentation: null,
			}),
		).toBe("---");
	});

	it("maps known actions to tone classes and falls back otherwise", () => {
		expect(getAuditActionBadgeClass("user_revoke_session")).toBe(
			"bg-destructive/10 text-destructive",
		);
		expect(getAuditActionBadgeClass("user_register")).toBe(
			"bg-success/10 text-success",
		);
		expect(getAuditActionBadgeClass("config_update")).toBe(
			"bg-primary-soft text-primary",
		);
		expect(getAuditActionBadgeClass("user_login")).toBe(
			"bg-warning/10 text-warning",
		);
		expect(getAuditActionBadgeClass("custom_action")).toBe(
			"bg-secondary text-muted-foreground",
		);
		expect(getAuditActionBadgeClass("toString")).toBe(
			"bg-secondary text-muted-foreground",
		);
		expect(getAuditActionBadgeClass(null as never)).toBe(
			"bg-secondary text-muted-foreground",
		);
	});
});
