import { describe, expect, it } from "vitest";
import type { AsterErrorCode as GeneratedAsterErrorCode } from "@/types/api";
import { ApiErrorCode, isApiErrorCode } from "@/types/apiErrorCode";

type RuntimeApiErrorCode = (typeof ApiErrorCode)[keyof typeof ApiErrorCode];
type MissingGeneratedApiErrorCodes = Exclude<
	GeneratedAsterErrorCode,
	RuntimeApiErrorCode
>;
type ExtraRuntimeApiErrorCodes = Exclude<
	RuntimeApiErrorCode,
	GeneratedAsterErrorCode
>;
type AssertNever<T extends never> = T;

const apiErrorCodeCoverageCheck: [
	AssertNever<MissingGeneratedApiErrorCodes>,
	AssertNever<ExtraRuntimeApiErrorCodes>,
] = [] as never;

describe("ApiErrorCode helpers", () => {
	it("covers every generated API error code without extra runtime values", () => {
		expect(apiErrorCodeCoverageCheck).toHaveLength(0);
	});

	it("accepts every runtime ApiErrorCode constant", () => {
		for (const code of Object.values(ApiErrorCode)) {
			expect(isApiErrorCode(code)).toBe(true);
		}
	});

	it("keeps ApiErrorCode runtime values unique", () => {
		const values = Object.values(ApiErrorCode);

		expect(new Set(values).size).toBe(values.length);
	});

	it.each([
		"",
		"AuthUsernameExists",
		"AUTH.USERNAME_EXISTS",
		"auth.username_exists ",
		" auth.username_exists",
		"auth_username_exists",
		"2000",
		"remote.dynamic",
	])("rejects non-generated or non-error API error code value %s", (value) => {
		expect(isApiErrorCode(value)).toBe(false);
	});
});
