import { describe, expect, it } from "vitest";
import {
	compactRecord,
	dateTimeLocalToIso,
	emptyToNull,
	emptyToUndefined,
	integerOrUndefined,
	numberOrUndefined,
	parseStringOrStringArray,
} from "./form";

describe("form helpers", () => {
	it("normalizes empty and whitespace strings", () => {
		expect(emptyToNull("")).toBeNull();
		expect(emptyToNull("   \t")).toBeNull();
		expect(emptyToNull("  value  ")).toBe("value");
		expect(emptyToUndefined("")).toBeUndefined();
		expect(emptyToUndefined("  ")).toBeUndefined();
		expect(emptyToUndefined("  value  ")).toBe("value");
	});

	it("parses finite numbers and truncates integers", () => {
		expect(numberOrUndefined("")).toBeUndefined();
		expect(numberOrUndefined(" not-a-number ")).toBeUndefined();
		expect(numberOrUndefined("Infinity")).toBeUndefined();
		expect(numberOrUndefined("12.5")).toBe(12.5);
		expect(numberOrUndefined(" -4 ")).toBe(-4);
		expect(integerOrUndefined("12.9")).toBe(12);
		expect(integerOrUndefined("-2.9")).toBe(-2);
		expect(integerOrUndefined("bad")).toBeUndefined();
	});

	it("converts local datetime values and rejects invalid dates", () => {
		expect(dateTimeLocalToIso("")).toBeUndefined();
		expect(dateTimeLocalToIso("   ")).toBeUndefined();
		expect(dateTimeLocalToIso("not-a-date")).toBeUndefined();
		expect(dateTimeLocalToIso("2026-06-15T12:30:00")).toBe(
			new Date("2026-06-15T12:30:00").toISOString(),
		);
	});

	it("parses JSON strings, arrays, newline lists, and plain text", () => {
		expect(parseStringOrStringArray("")).toBe("");
		expect(parseStringOrStringArray("   ")).toBe("");
		expect(parseStringOrStringArray('"json string"')).toBe("json string");
		expect(parseStringOrStringArray('["a", 1, null, true]')).toEqual([
			"a",
			"1",
			"null",
			"true",
		]);
		expect(parseStringOrStringArray("one\n  two  \n\nthree")).toEqual([
			"one",
			"two",
			"three",
		]);
		expect(parseStringOrStringArray("plain text")).toBe("plain text");
		expect(parseStringOrStringArray("123")).toBe("123");
		expect(parseStringOrStringArray("[not valid json")).toBe("[not valid json");
	});

	it("drops only undefined entries from records", () => {
		expect(
			compactRecord({
				empty: "",
				falseValue: false,
				missing: undefined,
				nullValue: null,
				zero: 0,
			}),
		).toEqual({ empty: "", falseValue: false, nullValue: null, zero: 0 });
	});
});
