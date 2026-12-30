import type { Vec3 } from "./math";

/**
 * Minecraft player cuboids and their vanilla UV rectangles, in skin layout
 * units (the classic 64×64 sheet; legacy 64×32 sheets scale the vertical axis
 * by 32). Coordinates match the backend preview engine: legs sit at y -12..0,
 * body 0..12, head 12..20, and arms 0..12.
 */

export type SkinArmModel = "default" | "slim";
export type PreviewLayer = "base" | "overlay" | "cape";
export type PreviewTextureKind = "skin" | "cape";
export type PreviewPart =
	"head" | "body" | "rightArm" | "leftArm" | "rightLeg" | "leftLeg" | "cape";

export type Rect = {
	x: number;
	y: number;
	width: number;
	height: number;
};

export type BoxUv = {
	front: Rect;
	back: Rect;
	left: Rect;
	right: Rect;
	top: Rect;
	bottom: Rect;
};

export type PreviewMesh = {
	id: string;
	part: PreviewPart;
	layer: PreviewLayer;
	texture: PreviewTextureKind;
	pivot: Vec3;
	/** Interleaved position(3), normal(3), uv(2) per vertex. */
	vertices: Float32Array;
	indices: Uint16Array;
};

export const SKIN_TEXTURE_UNITS = 64;
export const CAPE_TEXTURE_UNITS = { x: 64, y: 32 } as const;

// Shoulder joint placement shared by every arm mesh (base + overlay):
// X is the inward pull from the arm's top center toward the torso, Y is the
// joint height below the shoulder top. Tune these once and both layers follow.
const ARM_PIVOT_INWARD = 4;
const ARM_PIVOT_Y = 10.4;

export function isLegacySkinDimensions(width: number, height: number): boolean {
	return height * 2 === width;
}

type FaceSpec = {
	corners: readonly [Vec3, Vec3, Vec3, Vec3];
	normal: Vec3;
	rect: Rect;
	rotateUv180: boolean;
};

type MeshSpec = {
	id: string;
	part: PreviewPart;
	layer: PreviewLayer;
	texture: PreviewTextureKind;
	pivot: Vec3;
	box: { min: Vec3; max: Vec3 };
	uv: BoxUv;
	mirrorU?: boolean;
	transform?: (point: Vec3) => Vec3;
	transformNormal?: (normal: Vec3) => Vec3;
	uvScaleX: number;
	uvScaleY: number;
};

function rect(x: number, y: number, width: number, height: number): Rect {
	return { x, y, width, height };
}

function inflate(
	box: { min: Vec3; max: Vec3 },
	amount: number,
): { min: Vec3; max: Vec3 } {
	return {
		min: [box.min[0] - amount, box.min[1] - amount, box.min[2] - amount],
		max: [box.max[0] + amount, box.max[1] + amount, box.max[2] + amount],
	};
}

function headUv(layer: boolean): BoxUv {
	const x = layer ? 32 : 0;
	return {
		top: rect(x + 8, 0, 8, 8),
		bottom: rect(x + 16, 0, 8, 8),
		right: rect(x, 8, 8, 8),
		front: rect(x + 8, 8, 8, 8),
		left: rect(x + 16, 8, 8, 8),
		back: rect(x + 24, 8, 8, 8),
	};
}

function bodyUv(layer: boolean): BoxUv {
	const y = layer ? 32 : 16;
	return {
		top: rect(20, y, 8, 4),
		bottom: rect(28, y, 8, 4),
		right: rect(16, y + 4, 4, 12),
		front: rect(20, y + 4, 8, 12),
		left: rect(28, y + 4, 4, 12),
		back: rect(32, y + 4, 8, 12),
	};
}

function rightArmUv(layer: boolean, armWidth: number): BoxUv {
	const y = layer ? 32 : 16;
	const x1 = 44 + armWidth;
	return {
		top: rect(44, y, armWidth, 4),
		bottom: rect(x1, y, armWidth, 4),
		right: rect(40, y + 4, 4, 12),
		front: rect(44, y + 4, armWidth, 12),
		left: rect(x1, y + 4, 4, 12),
		back: rect(x1 + 4, y + 4, armWidth, 12),
	};
}

function leftArmUv(layer: boolean, legacy: boolean, armWidth: number): BoxUv {
	if (legacy) return rightArmUv(layer, armWidth);
	const x = layer ? 48 : 32;
	const x1 = x + 4 + armWidth;
	return {
		top: rect(x + 4, 48, armWidth, 4),
		bottom: rect(x1, 48, armWidth, 4),
		right: rect(x, 52, 4, 12),
		front: rect(x + 4, 52, armWidth, 12),
		left: rect(x1, 52, 4, 12),
		back: rect(x1 + 4, 52, armWidth, 12),
	};
}

function rightLegUv(layer: boolean): BoxUv {
	const y = layer ? 32 : 16;
	return {
		top: rect(4, y, 4, 4),
		bottom: rect(8, y, 4, 4),
		right: rect(0, y + 4, 4, 12),
		front: rect(4, y + 4, 4, 12),
		left: rect(8, y + 4, 4, 12),
		back: rect(12, y + 4, 4, 12),
	};
}

function leftLegUv(layer: boolean, legacy: boolean): BoxUv {
	if (legacy) return rightLegUv(layer);
	const x = layer ? 0 : 16;
	return {
		top: rect(x + 4, 48, 4, 4),
		bottom: rect(x + 8, 48, 4, 4),
		right: rect(x, 52, 4, 12),
		front: rect(x + 4, 52, 4, 12),
		left: rect(x + 8, 52, 4, 12),
		back: rect(x + 12, 52, 4, 12),
	};
}

function boxFaces(
	box: { min: Vec3; max: Vec3 },
	uv: BoxUv,
): readonly FaceSpec[] {
	const [x0, y0, z0] = box.min;
	const [x1, y1, z1] = box.max;
	return [
		{
			corners: [
				[x0, y0, z1],
				[x1, y0, z1],
				[x1, y1, z1],
				[x0, y1, z1],
			],
			normal: [0, 0, 1],
			rect: uv.front,
			rotateUv180: false,
		},
		{
			corners: [
				[x1, y0, z0],
				[x0, y0, z0],
				[x0, y1, z0],
				[x1, y1, z0],
			],
			normal: [0, 0, -1],
			rect: uv.back,
			rotateUv180: false,
		},
		{
			corners: [
				[x1, y0, z1],
				[x1, y0, z0],
				[x1, y1, z0],
				[x1, y1, z1],
			],
			normal: [1, 0, 0],
			rect: uv.left,
			rotateUv180: false,
		},
		{
			corners: [
				[x0, y0, z0],
				[x0, y0, z1],
				[x0, y1, z1],
				[x0, y1, z0],
			],
			normal: [-1, 0, 0],
			rect: uv.right,
			rotateUv180: false,
		},
		{
			corners: [
				[x0, y1, z1],
				[x1, y1, z1],
				[x1, y1, z0],
				[x0, y1, z0],
			],
			normal: [0, 1, 0],
			rect: uv.top,
			rotateUv180: false,
		},
		{
			corners: [
				[x0, y0, z0],
				[x1, y0, z0],
				[x1, y0, z1],
				[x0, y0, z1],
			],
			normal: [0, -1, 0],
			rect: uv.bottom,
			rotateUv180: true,
		},
	];
}

/**
 * Keep sampled UVs strictly inside each atlas rectangle. Faces that meet along
 * a cuboid edge otherwise interpolate exactly onto the rect boundary, where
 * NEAREST sampling picks the first texel of the neighbouring atlas region
 * (often transparent) and opens a background-colored seam line.
 */
export const UV_INSET = 0.01;

function faceUvs(
	faceRect: Rect,
	mirrorU: boolean,
	rotateUv180: boolean,
	scaleX: number,
	scaleY: number,
): [number, number][] {
	const x0 = (faceRect.x + UV_INSET) / scaleX;
	const x1 = (faceRect.x + faceRect.width - UV_INSET) / scaleX;
	const y0 = (faceRect.y + UV_INSET) / scaleY;
	const y1 = (faceRect.y + faceRect.height - UV_INSET) / scaleY;
	const left = mirrorU ? x1 : x0;
	const right = mirrorU ? x0 : x1;
	const corners: [number, number][] = [
		[left, y1],
		[right, y1],
		[right, y0],
		[left, y0],
	];
	return rotateUv180
		? [corners[2], corners[3], corners[0], corners[1]]
		: corners;
}

function buildMesh(spec: MeshSpec): PreviewMesh {
	const vertexData: number[] = [];
	const indexData: number[] = [];
	for (const face of boxFaces(spec.box, spec.uv)) {
		const uvs = faceUvs(
			face.rect,
			spec.mirrorU ?? false,
			face.rotateUv180,
			spec.uvScaleX,
			spec.uvScaleY,
		);
		const baseIndex = vertexData.length / 8;
		const normal = spec.transformNormal
			? spec.transformNormal(face.normal)
			: face.normal;
		for (let corner = 0; corner < 4; corner += 1) {
			const point = spec.transform
				? spec.transform(face.corners[corner])
				: face.corners[corner];
			const uv = uvs[corner];
			vertexData.push(
				point[0],
				point[1],
				point[2],
				normal[0],
				normal[1],
				normal[2],
				uv[0],
				uv[1],
			);
		}
		indexData.push(
			baseIndex,
			baseIndex + 1,
			baseIndex + 2,
			baseIndex,
			baseIndex + 2,
			baseIndex + 3,
		);
	}
	return {
		id: spec.id,
		part: spec.part,
		layer: spec.layer,
		texture: spec.texture,
		pivot: spec.pivot,
		vertices: new Float32Array(vertexData),
		indices: new Uint16Array(indexData),
	};
}

export function buildPlayerMeshes(
	model: SkinArmModel,
	options: { legacy?: boolean } = {},
): PreviewMesh[] {
	const legacy = options.legacy ?? false;
	const arm = model === "slim" ? 3 : 4;
	const uvScaleX = SKIN_TEXTURE_UNITS;
	const uvScaleY = legacy ? 32 : SKIN_TEXTURE_UNITS;

	const head = {
		min: [-4, 12, -4] as Vec3,
		max: [4, 20, 4] as Vec3,
	};
	const body = {
		min: [-4, 0, -2] as Vec3,
		max: [4, 12, 2] as Vec3,
	};
	const rightArm = {
		min: [-4 - arm, 0, -2] as Vec3,
		max: [-4, 12, 2] as Vec3,
	};
	const leftArm = {
		min: [4, 0, -2] as Vec3,
		max: [4 + arm, 12, 2] as Vec3,
	};
	const rightLeg = {
		min: [-4, -12, -2] as Vec3,
		max: [0, 0, 2] as Vec3,
	};
	const leftLeg = {
		min: [0, -12, -2] as Vec3,
		max: [4, 0, 2] as Vec3,
	};

	// One pivot per body part; base and overlay meshes always share it.
	const pivots = {
		body: [0, 0, 0] as Vec3,
		head: [0, 12, 0] as Vec3,
		leftArm: [ARM_PIVOT_INWARD + arm / 2, ARM_PIVOT_Y, 0] as Vec3,
		leftLeg: [2, 0, 0] as Vec3,
		rightArm: [-ARM_PIVOT_INWARD - arm / 2, ARM_PIVOT_Y, 0] as Vec3,
		rightLeg: [-2, 0, 0] as Vec3,
	};

	const base: MeshSpec[] = [
		{
			id: "head",
			part: "head",
			layer: "base",
			texture: "skin",
			pivot: pivots.head,
			box: head,
			uv: headUv(false),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "body",
			part: "body",
			layer: "base",
			texture: "skin",
			pivot: pivots.body,
			box: body,
			uv: bodyUv(false),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "right-arm",
			part: "rightArm",
			layer: "base",
			texture: "skin",
			pivot: pivots.rightArm,
			box: rightArm,
			uv: rightArmUv(false, arm),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "left-arm",
			part: "leftArm",
			layer: "base",
			texture: "skin",
			pivot: pivots.leftArm,
			box: leftArm,
			uv: leftArmUv(false, legacy, arm),
			mirrorU: legacy,
			uvScaleX,
			uvScaleY,
		},
		{
			id: "right-leg",
			part: "rightLeg",
			layer: "base",
			texture: "skin",
			pivot: pivots.rightLeg,
			box: rightLeg,
			uv: rightLegUv(false),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "left-leg",
			part: "leftLeg",
			layer: "base",
			texture: "skin",
			pivot: pivots.leftLeg,
			box: leftLeg,
			uv: leftLegUv(false, legacy),
			mirrorU: legacy,
			uvScaleX,
			uvScaleY,
		},
	];

	if (legacy) return base.map(buildMesh);

	const overlays: MeshSpec[] = [
		{
			id: "hat",
			part: "head",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.head,
			box: inflate(head, 0.5),
			uv: headUv(true),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "jacket",
			part: "body",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.body,
			box: inflate(body, 0.25),
			uv: bodyUv(true),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "right-sleeve",
			part: "rightArm",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.rightArm,
			box: inflate(rightArm, 0.25),
			uv: rightArmUv(true, arm),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "left-sleeve",
			part: "leftArm",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.leftArm,
			box: inflate(leftArm, 0.25),
			uv: leftArmUv(true, false, arm),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "right-pant",
			part: "rightLeg",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.rightLeg,
			box: inflate(rightLeg, 0.25),
			uv: rightLegUv(true),
			uvScaleX,
			uvScaleY,
		},
		{
			id: "left-pant",
			part: "leftLeg",
			layer: "overlay",
			texture: "skin",
			pivot: pivots.leftLeg,
			box: inflate(leftLeg, 0.25),
			uv: leftLegUv(true, false),
			uvScaleX,
			uvScaleY,
		},
	];

	return [...base, ...overlays].map(buildMesh);
}

/**
 * Cape box built the way vanilla renders it: a 10×16×1 cloth centred on the
 * back, mapped from the top-left 22×17 area of a 64×32 cape sheet. The local
 * face is rotated 180° around Y so the decorated face points away from the
 * player's back.
 */
export function buildCapeMesh(): PreviewMesh {
	const uv: BoxUv = {
		front: rect(1, 1, 10, 16),
		back: rect(12, 1, 10, 16),
		right: rect(0, 1, 1, 16),
		left: rect(11, 1, 1, 16),
		top: rect(1, 0, 10, 1),
		bottom: rect(11, 0, 10, 1),
	};
	return buildMesh({
		id: "cape",
		part: "cape",
		layer: "cape",
		texture: "cape",
		pivot: [0, 12, -2],
		box: { min: [-5, -16, -0.5], max: [5, 0, 0.5] },
		uv,
		transform: ([x, y, z]) => [-x, y + 12, -(z + 0.5) - 2],
		transformNormal: ([x, y, z]) => [-x, y, -z],
		uvScaleX: CAPE_TEXTURE_UNITS.x,
		uvScaleY: CAPE_TEXTURE_UNITS.y,
	});
}
