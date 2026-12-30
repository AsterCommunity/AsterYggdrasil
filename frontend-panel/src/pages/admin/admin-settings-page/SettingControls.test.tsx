import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import "@/i18n";
import type {
	ConfigSchemaItem,
	ConfigSchemaOption,
	SystemConfig,
} from "@/types/api";
import { SettingControl } from "./SettingControls";
import type { DraftValue } from "./settingsDraft";
import { createDraftArrayRow } from "./settingsDraft";

function makeConfig(overrides: Partial<SystemConfig> = {}): SystemConfig {
	return {
		category: "test",
		description: "Test setting",
		id: 1,
		is_sensitive: false,
		key: "test_setting",
		namespace: "test",
		requires_restart: false,
		source: "system",
		updated_at: "2026-06-15T00:00:00.000Z",
		updated_by: null,
		value: "",
		value_type: "string",
		visibility: "public",
		...overrides,
	};
}

function makeDraft(overrides: Partial<DraftValue> = {}): DraftValue {
	return {
		array: [],
		arrayRows: [],
		text: "",
		...overrides,
	};
}

function makeSchema(
	overrides: Partial<ConfigSchemaItem> = {},
): ConfigSchemaItem {
	return {
		category: "test",
		description: "Test setting",
		description_i18n_key: "",
		is_sealed: false,
		is_sensitive: false,
		key: "test_setting",
		label_i18n_key: "",
		options: [],
		requires_restart: false,
		value_type: "string",
		...overrides,
	};
}

function makeOption(
	overrides: Partial<ConfigSchemaOption> = {},
): ConfigSchemaOption {
	return {
		group: "config",
		label_i18n_key: "",
		value: "first_option",
		...overrides,
	};
}

function renderControl({
	config,
	draft,
	onChange = vi.fn(),
	schema,
}: {
	config: SystemConfig;
	draft: DraftValue;
	onChange?: (draft: DraftValue) => void;
	schema?: ConfigSchemaItem;
}) {
	const result = render(
		<SettingControl
			config={config}
			controlId="setting-control"
			draft={draft}
			labelledById="setting-label"
			onChange={onChange}
			schema={schema}
		/>,
	);
	return { ...result, onChange };
}

describe("SettingControl signing key pair", () => {
	it("shows only the rotate hint for a sealed signing key", () => {
		renderControl({
			config: makeConfig({
				key: "yggdrasil_signature_private_key",
				sealed: "set",
				value: "",
				value_type: "multiline",
			}),
			draft: makeDraft(),
		});

		expect(
			screen.getByText(
				/Stored encrypted\. Use "Rotate signing key" to replace it\./,
			),
		).toBeInTheDocument();
		expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
	});

	it("shows a stored string signing key read-only and falls back to empty", () => {
		const { unmount } = renderControl({
			config: makeConfig({
				key: "yggdrasil_signature_public_key",
				value: "-----BEGIN PUBLIC KEY-----",
				value_type: "multiline",
			}),
			draft: makeDraft(),
		});

		const textarea = screen.getByRole("textbox");
		expect(textarea).toHaveAttribute("readonly");
		expect(textarea).toHaveValue("-----BEGIN PUBLIC KEY-----");
		unmount();

		renderControl({
			config: makeConfig({
				key: "yggdrasil_signature_public_key",
				value: ["not", "a", "string"],
				value_type: "multiline",
			}),
			draft: makeDraft(),
		});
		expect(screen.getByRole("textbox")).toHaveValue("");
	});
});

describe("SettingControl sealed settings", () => {
	it("toggles clearing and keeping a stored sealed value", () => {
		const config = makeConfig({
			key: "auth_session_secret",
			sealed: "set",
			value: "***REDACTED***",
		});
		const draft = makeDraft();
		const { onChange } = renderControl({ config, draft });

		fireEvent.click(screen.getByRole("button", { name: "Clear" }));
		expect(onChange).toHaveBeenCalledWith({
			array: [],
			arrayRows: [],
			clear: true,
			text: "",
		});

		onChange.mockClear();
		const clearing = makeDraft({ array: ["kept"], clear: true, text: "" });
		renderControl({ config, draft: clearing, onChange });
		const input = screen.getByPlaceholderText("Cleared when you save");
		expect(input).toBeDisabled();
		fireEvent.click(screen.getByRole("button", { name: "Keep" }));
		expect(onChange).toHaveBeenCalledWith({ ...clearing, clear: false });
	});

	it("types a replacement for a not-set sealed value and clears the pending clear flag", () => {
		const config = makeConfig({
			key: "auth_smtp_secret",
			sealed: "not_set",
			value: "",
		});
		const draft = makeDraft({ clear: false });
		const { onChange } = renderControl({ config, draft });

		expect(
			screen.queryByRole("button", { name: "Clear" }),
		).not.toBeInTheDocument();
		const input = screen.getByPlaceholderText(
			"Type a new value to replace it; leave blank to keep it",
		);
		fireEvent.change(input, { target: { value: "new-secret" } });
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			clear: false,
			text: "new-secret",
		});
	});
});

describe("SettingControl boolean and number", () => {
	it("toggles boolean values between true and false", () => {
		const config = makeConfig({
			key: "feature_enabled",
			value_type: "boolean",
		});
		const draft = makeDraft({ text: "true" });
		const { onChange, unmount } = renderControl({ config, draft });

		expect(screen.getByText("Enabled")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("switch"));
		expect(onChange).toHaveBeenCalledWith({ ...draft, text: "false" });
		unmount();

		onChange.mockClear();
		renderControl({
			config,
			draft: makeDraft({ text: "false" }),
			onChange,
		});
		expect(screen.getByText("Disabled")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("switch"));
		expect(onChange).toHaveBeenCalledWith(
			expect.objectContaining({ text: "true" }),
		);
	});

	it("edits plain numeric settings", () => {
		const config = makeConfig({
			key: "background_task_max_concurrency",
			value_type: "number",
		});
		const draft = makeDraft({ text: "4" });
		const { onChange } = renderControl({ config, draft });

		const input = screen.getByRole("spinbutton");
		expect(input).toHaveValue(4);
		fireEvent.change(input, { target: { value: "8" } });
		expect(onChange).toHaveBeenCalledWith({ ...draft, text: "8" });
	});

	it("converts blank, invalid, and valid time-unit values", () => {
		const config = makeConfig({
			key: "auth_access_token_ttl_secs",
			value_type: "number",
		});
		const { onChange } = renderControl({
			config,
			draft: makeDraft({ text: "3600" }),
		});

		const input = screen.getByRole("spinbutton");
		expect(input).toHaveValue(1);
		expect(
			screen.getByRole("combobox", { name: "Time unit" }),
		).toHaveTextContent("Hours");

		fireEvent.change(input, { target: { value: "2" } });
		expect(onChange).toHaveBeenLastCalledWith(
			expect.objectContaining({ text: "7200" }),
		);

		fireEvent.change(input, { target: { value: "" } });
		expect(onChange).toHaveBeenLastCalledWith(
			expect.objectContaining({ text: "" }),
		);

		fireEvent.change(input, { target: { value: "-1" } });
		expect(onChange).toHaveBeenLastCalledWith(
			expect.objectContaining({ text: "-1" }),
		);
	});

	it("re-displays the value in the selected time unit", async () => {
		const config = makeConfig({
			key: "auth_access_token_ttl_secs",
			value_type: "number",
		});
		const { onChange } = renderControl({
			config,
			draft: makeDraft({ text: "3600" }),
		});

		fireEvent.click(screen.getByRole("combobox", { name: "Time unit" }));
		const minutesOption = await screen.findByRole("option", {
			name: "Minutes",
		});
		fireEvent.pointerDown(minutesOption);
		fireEvent.click(minutesOption);

		await waitFor(() => {
			expect(screen.getByRole("spinbutton")).toHaveValue(60);
		});
		expect(
			screen.getByRole("combobox", { name: "Time unit" }),
		).toHaveTextContent("Minutes");
		expect(onChange).not.toHaveBeenCalled();
	});
});

describe("SettingControl string enum", () => {
	it("selects enum options with translations and fallbacks", () => {
		const config = makeConfig({
			key: "mode_setting",
			value_type: "string_enum",
		});
		const draft = makeDraft({ array: ["stale"], text: "some_mode" });
		const { onChange } = renderControl({
			config,
			draft,
			schema: makeSchema({
				options: [
					makeOption({ label_i18n_key: "", value: "some_mode" }),
					makeOption({
						label_i18n_key: "missing_label_key",
						value: "other_mode",
					}),
					makeOption({
						group: "user",
						label_i18n_key: "settings_time_unit_hours",
						value: "hourly",
					}),
				],
				value_type: "string_enum",
			}),
		});

		const active = screen.getByRole("button", { name: "some_mode" });
		expect(active).toHaveAttribute("aria-pressed", "true");
		expect(screen.getByRole("button", { name: "other_mode" })).toHaveAttribute(
			"aria-pressed",
			"false",
		);
		expect(screen.getByRole("button", { name: "Hours" })).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "other_mode" }));
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			array: [],
			text: "other_mode",
		});
	});

	it("renders an empty enum fieldset when the schema has no options", () => {
		renderControl({
			config: makeConfig({ key: "empty_enum", value_type: "string_enum" }),
			draft: makeDraft(),
			schema: makeSchema({ options: [], value_type: "string_enum" }),
		});

		expect(screen.getByRole("group")).toBeInTheDocument();
		expect(screen.queryByRole("button")).not.toBeInTheDocument();
	});
});

describe("SettingControl enum sets", () => {
	const options: ConfigSchemaOption[] = [
		makeOption({ group: "config", value: "first_option" }),
		makeOption({ group: "config", value: "second_option" }),
		makeOption({
			group: "weird-group_",
			label_i18n_key: "missing_label_key",
			value: "third",
		}),
		makeOption({ group: "___", value: "___" }),
		makeOption({ group: "", value: "ungrouped" }),
	];
	const config = makeConfig({
		key: "recorded_actions",
		value_type: "string_enum_set",
	});
	const schema = makeSchema({
		options,
		value_type: "string_enum_set",
	});

	it("shows group and option labels with fallbacks and counts selections", () => {
		renderControl({
			config,
			draft: makeDraft({ array: ["first_option"] }),
			schema,
		});

		expect(screen.getByText("1 / 5 selected")).toBeInTheDocument();
		expect(screen.getByText("Config")).toBeInTheDocument();
		expect(screen.getByText("Weird Group")).toBeInTheDocument();
		expect(screen.getAllByText("___").length).toBeGreaterThan(0);
		expect(screen.getByText("Other")).toBeInTheDocument();
		expect(screen.getAllByText("Third").length).toBeGreaterThan(0);
		expect(screen.getByText("Ungrouped")).toBeInTheDocument();
		expect(screen.getByText("1/2")).toBeInTheDocument();
	});

	it("deselects and selects individual options", () => {
		const draft = makeDraft({ array: ["first_option"] });
		const { onChange } = renderControl({ config, draft, schema });

		fireEvent.click(screen.getByRole("button", { name: /first_option/ }));
		expect(onChange).toHaveBeenCalledWith({ ...draft, array: [] });

		onChange.mockClear();
		fireEvent.click(screen.getByRole("button", { name: /second_option/ }));
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			array: ["first_option", "second_option"],
		});
	});

	it("filters options by label, value, and group, then selects visible matches", () => {
		const draft = makeDraft({ array: ["first_option"] });
		const { onChange } = renderControl({ config, draft, schema });

		fireEvent.change(screen.getByPlaceholderText("Search actions..."), {
			target: { value: "weird" },
		});
		expect(screen.queryByText("Config")).not.toBeInTheDocument();
		expect(screen.getByText("0 selected in 1 visible")).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Select visible" }));
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			array: ["first_option", "third"],
		});
	});

	it("reports when a search filter matches no options", () => {
		renderControl({
			config,
			draft: makeDraft({ array: ["first_option"] }),
			schema,
		});

		fireEvent.change(screen.getByPlaceholderText("Search actions..."), {
			target: { value: "no-such-option" },
		});
		expect(screen.getByText("No matching actions.")).toBeInTheDocument();
		expect(screen.getByText("1 / 5 selected")).toBeInTheDocument();
	});

	it("selects all options in schema order and clears them", () => {
		const draft = makeDraft({ array: ["third"] });
		const { onChange } = renderControl({ config, draft, schema });

		fireEvent.click(screen.getByRole("button", { name: "Select all" }));
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			array: options.map((option) => option.value),
		});

		onChange.mockClear();
		fireEvent.click(screen.getByRole("button", { name: "Clear" }));
		expect(onChange).toHaveBeenCalledWith({ ...draft, array: [] });
	});

	it("explains an empty options list", () => {
		renderControl({
			config,
			draft: makeDraft(),
			schema: makeSchema({ options: [], value_type: "string_enum_set" }),
		});

		expect(
			screen.getByText("No fixed options were provided by the server."),
		).toBeInTheDocument();
	});

	it("delegates string arrays with fixed options to the enum-set control", () => {
		renderControl({
			config: makeConfig({
				key: "allowed_origins",
				value_type: "string_array",
			}),
			draft: makeDraft({ array: ["second_option"] }),
			schema: makeSchema({
				options,
				value_type: "string_array",
			}),
		});

		expect(screen.getByText("1 / 5 selected")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: /second_option/ }),
		).toHaveAttribute("aria-pressed", "true");
	});
});

describe("SettingControl string arrays", () => {
	const config = makeConfig({
		key: "public_site_urls",
		value_type: "string_array",
	});

	it("edits, adds, and removes array rows with trimmed values", () => {
		const rows = [
			createDraftArrayRow("https://a.example"),
			createDraftArrayRow("  "),
			createDraftArrayRow("https://c.example"),
		];
		const draft = makeDraft({
			array: ["https://a.example", "https://c.example"],
			arrayRows: rows,
		});
		const { onChange } = renderControl({ config, draft });

		const inputs = screen.getAllByRole("textbox");
		fireEvent.change(inputs[1] as HTMLElement, {
			target: { value: " https://b.example " },
		});
		expect(onChange).toHaveBeenLastCalledWith({
			...draft,
			array: ["https://a.example", "https://b.example", "https://c.example"],
			arrayRows: [
				rows[0],
				{ ...rows[1], value: " https://b.example " },
				rows[2],
			],
		});

		onChange.mockClear();
		fireEvent.click(screen.getAllByRole("button", { name: "Remove item" })[1]);
		expect(onChange).toHaveBeenLastCalledWith({
			...draft,
			array: ["https://a.example", "https://c.example"],
			arrayRows: [rows[0], rows[2]],
		});

		onChange.mockClear();
		fireEvent.click(screen.getByRole("button", { name: "Add item" }));
		const addCall = onChange.mock.calls[0]?.[0];
		expect(addCall?.arrayRows).toHaveLength(4);
		expect(addCall?.arrayRows[3]?.value).toBe("");
		expect(addCall?.array).toEqual([
			"https://a.example",
			"  ",
			"https://c.example",
			"",
		]);
	});

	it("skips blank rows when removing another row", () => {
		const rows = [createDraftArrayRow("  "), createDraftArrayRow("keep")];
		const draft = makeDraft({ array: ["keep"], arrayRows: rows });
		const { onChange } = renderControl({ config, draft });

		fireEvent.click(screen.getAllByRole("button", { name: "Remove item" })[1]);
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			array: [],
			arrayRows: [rows[0]],
		});
	});
});

describe("SettingControl multiline and plain text", () => {
	it("edits HTML multiline settings with line numbers", () => {
		const config = makeConfig({
			key: "mail_template_html",
			value: "<p>one</p>\n<p>two</p>",
			value_type: "multiline",
		});
		const draft = makeDraft({ text: config.value as string });
		const { onChange } = renderControl({ config, draft });

		expect(screen.getByText("HTML")).toBeInTheDocument();
		expect(screen.getByText("6")).toBeInTheDocument();
		const textarea = screen.getByRole("textbox");
		expect(textarea).toHaveValue("<p>one</p>\n<p>two</p>");
		fireEvent.change(textarea, { target: { value: "<p>three</p>" } });
		expect(onChange).toHaveBeenCalledWith({
			...draft,
			text: "<p>three</p>",
		});
	});

	it("marks sensitive multiline settings with a keep-current hint", () => {
		const config = makeConfig({
			key: "other_json",
			is_sensitive: true,
			value: "",
			value_type: "multiline",
		});
		renderControl({ config, draft: makeDraft() });

		expect(screen.getByText("JSON")).toBeInTheDocument();
		expect(
			screen.getByText("Leave blank to keep the current value"),
		).toBeInTheDocument();
		expect(
			screen.getByPlaceholderText("Leave blank to keep the current value"),
		).toBeInTheDocument();
	});

	it("edits plain and sensitive string settings", () => {
		const draft = makeDraft({ text: "plain" });
		const { onChange, unmount } = renderControl({
			config: makeConfig({ key: "plain_setting" }),
			draft,
		});

		const input = screen.getByRole("textbox");
		expect(input).toHaveAttribute("type", "text");
		fireEvent.change(input, { target: { value: "updated" } });
		expect(onChange).toHaveBeenLastCalledWith({ ...draft, text: "updated" });
		unmount();

		onChange.mockClear();
		const sensitiveDraft = makeDraft({ text: "" });
		renderControl({
			config: makeConfig({ is_sensitive: true, key: "secret_setting" }),
			draft: sensitiveDraft,
			onChange,
		});
		const password = screen.getByPlaceholderText(
			"Leave blank to keep the current value",
		);
		expect(password).toHaveAttribute("type", "password");
		fireEvent.change(password, { target: { value: "replacement" } });
		expect(onChange).toHaveBeenLastCalledWith({
			...sensitiveDraft,
			text: "replacement",
		});
	});
});
