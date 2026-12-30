import { describe, expect, it } from "vitest";
import { shortMinecraftProfileUuid } from "./minecraftProfile";

describe("shortMinecraftProfileUuid", () => {
	it("shortens long UUIDs to a head and tail", () => {
		expect(
			shortMinecraftProfileUuid("12345678-1234-5678-9abc-123456789abc"),
		).toBe("12345678…9abc");
	});

	it("keeps short ids unchanged", () => {
		expect(shortMinecraftProfileUuid("short-id")).toBe("short-id");
		expect(shortMinecraftProfileUuid("1234567890abcdef")).toBe(
			"1234567890abcdef",
		);
	});
});
