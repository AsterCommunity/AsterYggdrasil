import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import type { SystemConfig, TemplateVariableGroup } from "@/types/api";
import {
	buildMailTemplateGroups,
	formatMailTemplateGroupLabel,
	formatTemplateVariableGroupLabel,
} from "./settingsMailTemplates";

function makeConfig(key: string, id: number): SystemConfig {
	return {
		category: "mail.template",
		description: key,
		id,
		is_sensitive: false,
		key,
		namespace: "mail",
		requires_restart: false,
		source: "system",
		updated_at: "2026-06-15T00:00:00.000Z",
		updated_by: null,
		value: key,
		value_type: "string",
		visibility: "private",
	};
}

function makeT(translations: Record<string, string> = {}) {
	return ((key: string) =>
		Object.hasOwn(translations, key) ? translations[key] : key) as TFunction<
		"translation",
		undefined
	>;
}

function makeVariableGroup(
	overrides: Partial<TemplateVariableGroup> = {},
): TemplateVariableGroup {
	return {
		category: "mail.template",
		label_i18n_key: "",
		template_code: "password_reset",
		variables: [],
		...overrides,
	};
}

describe("buildMailTemplateGroups", () => {
	it("groups configs by template code, orders fields, and orders known templates", () => {
		const configs = [
			makeConfig("mail_template_password_reset_html", 1),
			makeConfig("mail_template_unknown_zebra_subject", 2),
			makeConfig("mail_template_custom_extra", 3),
			makeConfig("mail_template_register_activation_subject", 4),
			makeConfig("mail_template_password_reset_subject", 5),
			makeConfig("mail_template_unknown_alpha_subject", 6),
			makeConfig("mail_template_custom_extra", 7),
			makeConfig("mail_template_password_reset_notice_subject", 8),
			makeConfig("mail_template_register_activation_html", 9),
		];

		const groups = buildMailTemplateGroups("mail.template", configs);

		expect(groups.map((group) => group.templateCode)).toEqual([
			"register_activation",
			"password_reset",
			"password_reset_notice",
			"custom_extra",
			"unknown_alpha",
			"unknown_zebra",
		]);
		expect(groups.map((group) => group.groupKey)).toEqual([
			"mail.template:register_activation",
			"mail.template:password_reset",
			"mail.template:password_reset_notice",
			"mail.template:custom_extra",
			"mail.template:unknown_alpha",
			"mail.template:unknown_zebra",
		]);
		const resetGroup = groups.find(
			(group) => group.templateCode === "password_reset",
		);
		expect(resetGroup?.configs.map((config) => config.key)).toEqual([
			"mail_template_password_reset_subject",
			"mail_template_password_reset_html",
		]);
		const customGroup = groups.find(
			(group) => group.templateCode === "custom_extra",
		);
		expect(customGroup?.configs.map((config) => config.id)).toEqual([3, 7]);
		const activationGroup = groups.find(
			(group) => group.templateCode === "register_activation",
		);
		expect(activationGroup?.configs.map((config) => config.key)).toEqual([
			"mail_template_register_activation_subject",
			"mail_template_register_activation_html",
		]);
	});

	it("keeps keys without the mail prefix or suffix as their own template code", () => {
		const groups = buildMailTemplateGroups("mail.template", [
			makeConfig("plain_key", 1),
			makeConfig("mail_template_password_reset_subject", 2),
		]);

		expect(groups.map((group) => group.templateCode)).toEqual([
			"password_reset",
			"plain_key",
		]);
	});

	it("returns an empty list for no configs", () => {
		expect(buildMailTemplateGroups("mail.template", [])).toEqual([]);
	});
});

describe("formatMailTemplateGroupLabel", () => {
	it("prefers the translated group label", () => {
		const t = makeT({
			settings_mail_template_group_password_reset: "Password reset",
		});

		expect(formatMailTemplateGroupLabel("password_reset", t)).toBe(
			"Password reset",
		);
	});

	it("humanizes the template code when no translation exists", () => {
		expect(formatMailTemplateGroupLabel("password_reset", makeT())).toBe(
			"Password Reset",
		);
	});
});

describe("formatTemplateVariableGroupLabel", () => {
	it("uses the group label translation when present", () => {
		const t = makeT({
			settings_mail_template_group_password_reset: "Password reset",
		});

		expect(
			formatTemplateVariableGroupLabel(
				makeVariableGroup({
					label_i18n_key: "settings_mail_template_group_password_reset",
				}),
				t,
			),
		).toBe("Password reset");
	});

	it("falls back to the mail template group label, then humanized code", () => {
		const t = makeT({
			settings_mail_template_group_password_reset: "Password reset",
		});

		expect(
			formatTemplateVariableGroupLabel(
				makeVariableGroup({ label_i18n_key: "missing_variable_group_key" }),
				t,
			),
		).toBe("Password reset");

		expect(
			formatTemplateVariableGroupLabel(
				makeVariableGroup({ label_i18n_key: "", template_code: "reset_note" }),
				makeT(),
			),
		).toBe("Reset Note");
	});
});
