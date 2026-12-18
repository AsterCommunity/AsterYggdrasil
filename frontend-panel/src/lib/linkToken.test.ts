import { describe, expect, it } from "vitest";
import { readLinkToken } from "./linkToken";

describe("readLinkToken", () => {
	it("reads the token from the fragment", () => {
		expect(readLinkToken("#token=abc-DEF_123")).toBe("abc-DEF_123");
	});

	it("reads it beside other fragment values", () => {
		expect(readLinkToken("#token=abc&pending=42")).toBe("abc");
	});

	it("is empty without a token", () => {
		expect(readLinkToken("")).toBe("");
		expect(readLinkToken("#")).toBe("");
		expect(readLinkToken("#token=")).toBe("");
		expect(readLinkToken("#other=1")).toBe("");
	});
});
