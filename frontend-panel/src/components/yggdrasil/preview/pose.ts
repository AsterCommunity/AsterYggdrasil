/**
 * Idle pose for the 3D skin preview. The angles follow the classic
 * Minecraft-thin arm swing and cape sway, kept small enough to read as
 * breathing rather than a loop the user has to wait through.
 */

export const CAPE_REST_ANGLE = Math.PI * 0.06;

export type PreviewPose = {
	cape: { x: number };
	head: { x: number; y: number };
	leftArm: { z: number };
	leftLeg: { x: number };
	rightArm: { z: number };
	rightLeg: { x: number };
};

function restPose(): PreviewPose {
	return {
		cape: { x: CAPE_REST_ANGLE },
		head: { x: 0, y: 0 },
		leftArm: { z: 0 },
		leftLeg: { x: 0 },
		rightArm: { z: 0 },
		rightLeg: { x: 0 },
	};
}

export function computeIdlePose(
	elapsedSeconds: number,
	reducedMotion: boolean,
): PreviewPose {
	if (reducedMotion) return restPose();

	const t = elapsedSeconds * 2;
	const basicArmRotationZ = Math.PI * 0.02;
	return {
		cape: { x: CAPE_REST_ANGLE + Math.sin(t) * 0.01 },
		head: { x: 0, y: 0 },
		leftArm: { z: Math.cos(t) * 0.03 + basicArmRotationZ },
		leftLeg: { x: 0 },
		rightArm: { z: Math.cos(t + Math.PI) * 0.03 - basicArmRotationZ },
		rightLeg: { x: 0 },
	};
}
