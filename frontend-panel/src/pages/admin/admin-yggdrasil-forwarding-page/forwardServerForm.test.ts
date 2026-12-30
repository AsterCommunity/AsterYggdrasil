import { describe, expect, it } from "vitest";
import type { AdminYggdrasilSessionForwardServerInfo } from "@/types/api";
import {
	createPayload,
	DEFAULT_PAGE_SIZE,
	DEFAULT_SORT,
	emptyForm,
	formFromServer,
	PAGE_SIZE_OPTIONS,
	parseForwardSort,
	SORT_OPTIONS,
	updatePayload,
} from "./forwardServerForm";

function server(
	overrides: Partial<AdminYggdrasilSessionForwardServerInfo> = {},
): AdminYggdrasilSessionForwardServerInfo {
	return {
		base_url: "https://fallback.example.com",
		call_order: 0,
		created_at: "2026-01-01T00:00:00Z",
		display_name: "Fallback",
		enabled: true,
		id: 1,
		is_local: false,
		local: false,
		priority: 100,
		texture_forward_enabled: false,
		timeout_ms: 1500,
		updated_at: "2026-01-01T00:00:00Z",
		weight: 1,
		...overrides,
	} as AdminYggdrasilSessionForwardServerInfo;
}

describe("forwardServerForm constants and parsing", () => {
	it("exposes page size and sort defaults", () => {
		expect(PAGE_SIZE_OPTIONS).toEqual([20, 50, 100]);
		expect(DEFAULT_PAGE_SIZE).toBe(20);
		expect(SORT_OPTIONS).toEqual(["call_order", "id"]);
		expect(DEFAULT_SORT).toBe("call_order");
	});

	it("returns the default sort for missing or unknown values", () => {
		expect(parseForwardSort("id")).toBe("id");
		expect(parseForwardSort("call_order")).toBe("call_order");
		expect(parseForwardSort(null)).toBe("call_order");
		expect(parseForwardSort("priority")).toBe("call_order");
	});
});

describe("form conversion", () => {
	it("returns the default empty form", () => {
		expect(emptyForm()).toEqual({
			baseUrl: "",
			displayName: "",
			enabled: true,
			priority: "100",
			textureForwardEnabled: false,
			timeoutMs: "1500",
			weight: "1",
		});
	});

	it("converts a server into form strings and fills a missing base URL", () => {
		expect(
			formFromServer(
				server({
					base_url: "https://one.example.com",
					display_name: "One",
					enabled: false,
					priority: 7,
					texture_forward_enabled: true,
					timeout_ms: 250,
					weight: 9,
				}),
			),
		).toEqual({
			baseUrl: "https://one.example.com",
			displayName: "One",
			enabled: false,
			priority: "7",
			textureForwardEnabled: true,
			timeoutMs: "250",
			weight: "9",
		});
		expect(formFromServer(server({ base_url: null })).baseUrl).toBe("");
	});
});

describe("createPayload", () => {
	it("trims text and parses numeric fields", () => {
		expect(
			createPayload({
				baseUrl: "  https://one.example.com  ",
				displayName: "  One  ",
				enabled: false,
				priority: "12",
				textureForwardEnabled: true,
				timeoutMs: "800",
				weight: "3",
			}),
		).toEqual({
			base_url: "https://one.example.com",
			display_name: "One",
			enabled: false,
			priority: 12,
			texture_forward_enabled: true,
			timeout_ms: 800,
			weight: 3,
		});
	});

	it("falls back to defaults for non-numeric values", () => {
		expect(
			createPayload({
				baseUrl: "https://one.example.com",
				displayName: "One",
				enabled: true,
				priority: "abc",
				textureForwardEnabled: false,
				timeoutMs: "",
				weight: "NaN",
			}),
		).toMatchObject({
			priority: 100,
			timeout_ms: 1500,
			weight: 1,
		});
	});
});

describe("updatePayload", () => {
	it("sends only fields that changed from the snapshot", () => {
		const baseline = server({
			base_url: "https://one.example.com",
			display_name: "One",
			enabled: true,
			priority: 10,
			texture_forward_enabled: false,
			timeout_ms: 500,
			weight: 2,
		});

		expect(
			updatePayload(
				{
					baseUrl: "https://one.example.com",
					displayName: "One",
					enabled: true,
					priority: "10",
					textureForwardEnabled: false,
					timeoutMs: "500",
					weight: "2",
				},
				baseline,
			),
		).toEqual({});

		expect(
			updatePayload(
				{
					baseUrl: " https://two.example.com ",
					displayName: " Two ",
					enabled: false,
					priority: "20",
					textureForwardEnabled: true,
					timeoutMs: "900",
					weight: "4",
				},
				baseline,
			),
		).toEqual({
			base_url: "https://two.example.com",
			display_name: "Two",
			enabled: false,
			priority: 20,
			texture_forward_enabled: true,
			timeout_ms: 900,
			weight: 4,
		});
	});

	it("falls back to the snapshot values for invalid numbers", () => {
		const baseline = server({ priority: 10, timeout_ms: 500, weight: 2 });
		const result = updatePayload(
			{
				baseUrl: "https://fallback.example.com",
				displayName: "Fallback",
				enabled: true,
				priority: "nope",
				textureForwardEnabled: false,
				timeoutMs: "nope",
				weight: "nope",
			},
			baseline,
		);

		expect(result).toEqual({});
	});

	it("never changes base URL or texture forwarding for a local server", () => {
		const baseline = server({
			base_url: null,
			display_name: "Local",
			local: true,
			texture_forward_enabled: false,
		});
		const result = updatePayload(
			{
				baseUrl: "https://ignored.example.com",
				displayName: "Local",
				enabled: true,
				priority: "100",
				textureForwardEnabled: true,
				timeoutMs: "1500",
				weight: "1",
			},
			baseline,
		);

		expect(result).toEqual({});
	});

	it("sends a base URL change for a server that previously had none", () => {
		const baseline = server({ base_url: null, display_name: "Fallback" });
		expect(
			updatePayload(
				{
					...emptyForm(),
					baseUrl: "https://new.example.com",
					displayName: "Fallback",
				},
				baseline,
			),
		).toEqual({ base_url: "https://new.example.com" });
	});
});
