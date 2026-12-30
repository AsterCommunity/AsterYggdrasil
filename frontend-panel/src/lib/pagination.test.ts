import { describe, expect, it } from "vitest";
import {
	parsePageSizeSearchParam,
	parseSortOrderSearchParam,
	parseSortSearchParam,
} from "./pagination";

describe("parsePageSizeSearchParam", () => {
	const options = [10, 20, 50] as const;

	it("returns an offered numeric page size", () => {
		expect(parsePageSizeSearchParam("20", options, 10)).toBe(20);
		expect(parsePageSizeSearchParam("10", options, 50)).toBe(10);
	});

	it("falls back to the default for missing, invalid, or unoffered values", () => {
		expect(parsePageSizeSearchParam(null, options, 20)).toBe(20);
		expect(parsePageSizeSearchParam("", options, 20)).toBe(20);
		expect(parsePageSizeSearchParam("abc", options, 20)).toBe(20);
		expect(parsePageSizeSearchParam("15", options, 20)).toBe(20);
		expect(parsePageSizeSearchParam("20abc", options, 20)).toBe(20);
		expect(parsePageSizeSearchParam("50", options, 10)).toBe(50);
	});
});

describe("parseSortSearchParam", () => {
	const options = ["created_at", "name"] as const;

	it("returns an offered sort field", () => {
		expect(parseSortSearchParam("name", options, "created_at")).toBe("name");
	});

	it("falls back for missing, unknown, or differently-cased values", () => {
		expect(parseSortSearchParam(null, options, "created_at")).toBe(
			"created_at",
		);
		expect(parseSortSearchParam("", options, "name")).toBe("name");
		expect(parseSortSearchParam("email", options, "name")).toBe("name");
		expect(parseSortSearchParam("NAME", options, "created_at")).toBe(
			"created_at",
		);
	});
});

describe("parseSortOrderSearchParam", () => {
	it.each(["asc", "desc"] as const)("accepts %s", (order) => {
		expect(parseSortOrderSearchParam(order, "asc")).toBe(order);
		expect(parseSortOrderSearchParam(order, "desc")).toBe(order);
	});

	it.each([null, "", "ASC", "descending", "random"])(
		"falls back to the caller default for %j",
		(value) => {
			expect(parseSortOrderSearchParam(value, "asc")).toBe("asc");
			expect(parseSortOrderSearchParam(value, "desc")).toBe("desc");
		},
	);
});
