/**
 * Poses for the 3D skin preview. Presets are fixed frames a caller can pick
 * directly (`stand`, `wave`, `walk`); the `idle` motion layers a small arm
 * sway and cape drift on top of the standing pose.
 */

export const CAPE_REST_ANGLE = Math.PI * 0.06;
const BASIC_ARM_REST_ANGLE = Math.PI * 0.02;

export type PreviewPose = {
	cape: { x: number };
	head: { x: number; y: number; z: number };
	leftArm: { x: number; z: number };
	leftLeg: { x: number; z: number };
	rightArm: { x: number; z: number };
	rightLeg: { x: number; z: number };
};

export const SKIN_POSE_NAMES = ["stand", "hero", "wave", "walk"] as const;
export type SkinPoseName = (typeof SKIN_POSE_NAMES)[number];

export const PREVIEW_ACTION_NAMES = ["idle", "wave", "walk"] as const;
export type PreviewActionName = (typeof PREVIEW_ACTION_NAMES)[number];

// Hero showcase pose used by the account home spotlight. Tune these two
// angles (radians) plus the head/leg rows in `hero` below.
const HERO_LEG_ANGLE = 0.06;
const HERO_HEAD_TILT = 0.06;
const HERO_HEAD_YAW = 0.23;

function standPose(): PreviewPose {
	return {
		cape: { x: CAPE_REST_ANGLE },
		head: { x: 0, y: 0, z: 0 },
		leftArm: { x: 0, z: BASIC_ARM_REST_ANGLE },
		leftLeg: { x: 0, z: 0 },
		rightArm: { x: 0, z: -BASIC_ARM_REST_ANGLE },
		rightLeg: { x: 0, z: 0 },
	};
}

/** Fixed, directly usable poses for static showcases. */
export const SKIN_POSE_PRESETS: Record<SkinPoseName, PreviewPose> = {
	// Neutral relaxed stance used by the regular previews.
	stand: standPose(),
	// Account-home hero pose: legs slightly apart, head tilted a bit.
	hero: {
		...standPose(),
		head: { x: 0, y: HERO_HEAD_YAW, z: HERO_HEAD_TILT },
		leftLeg: { x: 0, z: HERO_LEG_ANGLE },
		rightLeg: { x: 0, z: -HERO_LEG_ANGLE },
	},
	// Right hand raised beside the head.
	wave: {
		...standPose(),
		head: { x: -0.04, y: -0.08, z: 0.1 },
		rightArm: { x: -0.18, z: -Math.PI * 0.86 },
	},
	// Mid-stride frame: opposite arm and leg swing.
	walk: {
		...standPose(),
		cape: { x: CAPE_REST_ANGLE + 0.08 },
		head: { x: 0.05, y: 0.08, z: 0 },
		leftArm: { x: -0.5, z: BASIC_ARM_REST_ANGLE },
		leftLeg: { x: 0.5, z: 0.02 },
		rightArm: { x: 0.5, z: -BASIC_ARM_REST_ANGLE },
		rightLeg: { x: -0.5, z: -0.02 },
	},
};

export function computeIdlePose(
	elapsedSeconds: number,
	reducedMotion: boolean,
	pose: SkinPoseName = "stand",
): PreviewPose {
	const base = SKIN_POSE_PRESETS[pose];
	if (reducedMotion || pose === "wave" || pose === "walk") return base;

	const t = elapsedSeconds * 2;
	return {
		...base,
		cape: { x: CAPE_REST_ANGLE + Math.sin(t) * 0.01 },
		leftArm: { x: 0, z: Math.cos(t) * 0.03 + BASIC_ARM_REST_ANGLE },
		rightArm: { x: 0, z: Math.cos(t + Math.PI) * 0.03 - BASIC_ARM_REST_ANGLE },
	};
}

/** Animated actions offered by the preview controls. */
export function computeActionPose(
	action: PreviewActionName,
	elapsedSeconds: number,
	reducedMotion: boolean,
): PreviewPose {
	if (action === "idle") return computeIdlePose(elapsedSeconds, reducedMotion);
	if (reducedMotion) return SKIN_POSE_PRESETS[action];

	const base = SKIN_POSE_PRESETS[action];
	if (action === "wave") {
		const t = elapsedSeconds * 5;
		return {
			...base,
			cape: { x: CAPE_REST_ANGLE + Math.sin(t / 2) * 0.01 },
			rightArm: {
				...base.rightArm,
				z: base.rightArm.z + Math.sin(t) * 0.22,
			},
		};
	}

	const t = elapsedSeconds * 6.3;
	return {
		...base,
		cape: { x: CAPE_REST_ANGLE + Math.sin(t / 1.5) * 0.06 },
		head: { x: Math.sin(t / 5) * 0.1, y: Math.sin(t / 4) * 0.2, z: 0 },
		leftArm: {
			x: Math.sin(t + Math.PI) * 0.5,
			z: Math.cos(t) * 0.03 + BASIC_ARM_REST_ANGLE,
		},
		leftLeg: { x: Math.sin(t) * 0.5, z: 0.02 },
		rightArm: {
			x: Math.sin(t) * 0.5,
			z: Math.cos(t + Math.PI) * 0.03 - BASIC_ARM_REST_ANGLE,
		},
		rightLeg: { x: Math.sin(t + Math.PI) * 0.5, z: -0.02 },
	};
}
