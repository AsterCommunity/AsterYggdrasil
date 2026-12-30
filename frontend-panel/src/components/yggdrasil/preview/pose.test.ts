import { describe, expect, it } from "vitest";
import {
	CAPE_REST_ANGLE,
	computeActionPose,
	computeIdlePose,
	PREVIEW_ACTION_NAMES,
	SKIN_POSE_NAMES,
	SKIN_POSE_PRESETS,
} from "./pose";

describe("skin pose presets", () => {
	it("exposes the documented static presets", () => {
		expect(SKIN_POSE_NAMES).toEqual(["stand", "hero", "wave", "walk"]);
		expect(Object.keys(SKIN_POSE_PRESETS)).toEqual([...SKIN_POSE_NAMES]);
	});

	it("keeps a still relaxed rest pose when reduced motion is requested", () => {
		const pose = computeIdlePose(12.5, true);
		expect(pose.leftArm.z).toBeCloseTo(Math.PI * 0.02);
		expect(pose.rightArm.z).toBeCloseTo(-Math.PI * 0.02);
		expect(pose.head).toEqual({ x: 0, y: 0, z: 0 });
		expect(pose.leftLeg.x).toBe(0);
		expect(pose.rightLeg.x).toBe(0);
		expect(pose.leftLeg.z).toBe(0);
		expect(pose.rightLeg.z).toBe(0);
		expect(pose.cape.x).toBe(CAPE_REST_ANGLE);
	});

	it("swings the arms outward on opposite phases for the idle motion", () => {
		const start = computeIdlePose(0, false);
		const halfCycle = computeIdlePose(Math.PI / 4, false);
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

	it("keeps the hero pose local to the account home spotlight", () => {
		const hero = SKIN_POSE_PRESETS.hero;
		expect(hero.head.z).not.toBe(0);
		expect(hero.leftLeg.z).toBeGreaterThan(0);
		expect(hero.rightLeg.z).toBeLessThan(0);
		expect(hero.leftLeg.z).toBeCloseTo(-hero.rightLeg.z);
		// The regular neutral stand keeps legs closed and head straight.
		expect(SKIN_POSE_PRESETS.stand.leftLeg.z).toBe(0);
		expect(SKIN_POSE_PRESETS.stand.rightLeg.z).toBe(0);
		expect(SKIN_POSE_PRESETS.stand.head).toEqual({ x: 0, y: 0, z: 0 });
		expect(computeIdlePose(5, true)).toEqual(SKIN_POSE_PRESETS.stand);
	});

	it("animates the action cycle and falls back to still frames under reduced motion", () => {
		expect(PREVIEW_ACTION_NAMES).toEqual(["idle", "wave", "walk"]);
		const waveA = computeActionPose("wave", 0, false);
		const waveB = computeActionPose("wave", 0.3, false);
		expect(waveA.rightArm.z).not.toBeCloseTo(waveB.rightArm.z);
		expect(waveA.leftArm).toEqual(SKIN_POSE_PRESETS.stand.leftArm);
		expect(computeActionPose("wave", 3, true)).toEqual(SKIN_POSE_PRESETS.wave);

		const walkA = computeActionPose("walk", 0, false);
		const walkB = computeActionPose("walk", 0.25, false);
		expect(walkA.leftLeg.x).not.toBeCloseTo(walkB.leftLeg.x);
		expect(computeActionPose("walk", 3, true)).toEqual(SKIN_POSE_PRESETS.walk);
		expect(computeActionPose("idle", 2, false)).toEqual(
			computeIdlePose(2, false),
		);
	});

	it("gives wave and walk distinct, stable limb angles", () => {
		const wave = SKIN_POSE_PRESETS.wave;
		expect(wave.rightArm.z).toBeLessThan(-1.5);
		expect(wave.leftArm).toEqual(SKIN_POSE_PRESETS.stand.leftArm);

		const walk = SKIN_POSE_PRESETS.walk;
		expect(walk.leftLeg.x).toBeCloseTo(0.5);
		expect(walk.rightLeg.x).toBeCloseTo(-0.5);
		expect(walk.leftArm.x).toBeCloseTo(-0.5);
		expect(walk.rightArm.x).toBeCloseTo(0.5);
		// Preset frames never drift with elapsed time.
		expect(computeIdlePose(9, false, "walk")).toEqual(walk);
		expect(computeIdlePose(0, false, "wave")).toEqual(wave);
	});
});
