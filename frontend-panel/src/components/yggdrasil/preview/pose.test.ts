import { describe, expect, it } from "vitest";
import { CAPE_REST_ANGLE, computeIdlePose } from "./pose";

describe("computeIdlePose", () => {
	it("keeps a still rest pose when reduced motion is requested", () => {
		const pose = computeIdlePose(12.5, true);
		expect(pose.leftArm.z).toBe(0);
		expect(pose.rightArm.z).toBe(0);
		expect(pose.head).toEqual({ x: 0, y: 0 });
		expect(pose.leftLeg.x).toBe(0);
		expect(pose.rightLeg.x).toBe(0);
		expect(pose.cape.x).toBe(CAPE_REST_ANGLE);
	});

	it("swings the arms outward on opposite phases", () => {
		const start = computeIdlePose(0, false);
		const halfCycle = computeIdlePose(Math.PI / 4, false);
		// cos(0) and cos(pi) are opposite signs around each arm's rest tilt.
		expect(start.leftArm.z).toBeGreaterThan(0);
		expect(start.rightArm.z).toBeLessThan(0);
		expect(halfCycle.leftArm.z).toBeCloseTo(Math.PI * 0.02);
		expect(halfCycle.rightArm.z).toBeCloseTo(-Math.PI * 0.02);
	});

	it("keeps the sway subtle and the cape above its rest angle", () => {
		for (const elapsed of [0, 0.5, 1.5, 4, 30]) {
			const pose = computeIdlePose(elapsed, false);
			expect(Math.abs(pose.leftArm.z)).toBeLessThan(0.1);
			expect(Math.abs(pose.rightArm.z)).toBeLessThan(0.1);
			expect(pose.cape.x).toBeGreaterThan(CAPE_REST_ANGLE - 0.011);
			expect(pose.cape.x).toBeLessThan(CAPE_REST_ANGLE + 0.011);
		}
	});
});
