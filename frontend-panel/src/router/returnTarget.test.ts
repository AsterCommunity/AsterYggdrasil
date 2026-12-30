import type { NavigateFunction } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";

const landingMock = vi.hoisted(() => ({
	goToLandingPage: vi.fn(),
}));

vi.mock("@/lib/landing", () => ({
	goToLandingPage: landingMock.goToLandingPage,
}));

import { leaveForReturnTarget } from "./returnTarget";

const navigate = vi.fn() as unknown as NavigateFunction;

beforeEach(() => {
	vi.mocked(navigate).mockReset();
	landingMock.goToLandingPage.mockReset();
});

describe("leaveForReturnTarget", () => {
	it("navigates inside the app with replace history", () => {
		leaveForReturnTarget(navigate, "/app/account/wardrobe?q=blue&tag=3");

		expect(navigate).toHaveBeenCalledWith(
			"/app/account/wardrobe?q=blue&tag=3",
			{ replace: true },
		);
		expect(landingMock.goToLandingPage).not.toHaveBeenCalled();
	});

	it.each(["/textures", "/textures/42?tab=preview"])(
		"performs a full landing navigation for texture library target %s",
		(target) => {
			leaveForReturnTarget(navigate, target);

			expect(landingMock.goToLandingPage).toHaveBeenCalledWith(target);
			expect(navigate).not.toHaveBeenCalled();
		},
	);

	it.each([null, undefined, "", "https://evil.example", "/app/login?next=x"])(
		"falls back to the account home for unsafe target %j",
		(value) => {
			leaveForReturnTarget(navigate, value);

			expect(navigate).toHaveBeenCalledWith("/app/account", {
				replace: true,
			});
			expect(landingMock.goToLandingPage).not.toHaveBeenCalled();
		},
	);
});
