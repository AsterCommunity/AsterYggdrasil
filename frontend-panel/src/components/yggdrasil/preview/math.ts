/**
 * Minimal column-major 4x4 matrix helpers for the in-house skin preview
 * renderer. Everything here is pure so the WebGL stage can be tested without
 * a real graphics context.
 */

export type Vec3 = readonly [number, number, number];
export type Mat4 = Float32Array;

export function identity(): Mat4 {
	return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
}

/** Returns `a * b` so applying the result equals applying `b`, then `a`. */
export function multiply(a: Mat4, b: Mat4): Mat4 {
	const out = new Float32Array(16);
	for (let column = 0; column < 4; column += 1) {
		for (let row = 0; row < 4; row += 1) {
			let sum = 0;
			for (let k = 0; k < 4; k += 1) {
				sum += a[k * 4 + row] * b[column * 4 + k];
			}
			out[column * 4 + row] = sum;
		}
	}
	return out;
}

export function translation(x: number, y: number, z: number): Mat4 {
	const out = identity();
	out[12] = x;
	out[13] = y;
	out[14] = z;
	return out;
}

export function rotationX(angle: number): Mat4 {
	const cos = Math.cos(angle);
	const sin = Math.sin(angle);
	const out = identity();
	out[5] = cos;
	out[6] = sin;
	out[9] = -sin;
	out[10] = cos;
	return out;
}

export function rotationY(angle: number): Mat4 {
	const cos = Math.cos(angle);
	const sin = Math.sin(angle);
	const out = identity();
	out[0] = cos;
	out[2] = -sin;
	out[8] = sin;
	out[10] = cos;
	return out;
}

export function rotationZ(angle: number): Mat4 {
	const cos = Math.cos(angle);
	const sin = Math.sin(angle);
	const out = identity();
	out[0] = cos;
	out[1] = sin;
	out[4] = -sin;
	out[5] = cos;
	return out;
}

/** Rotation about `pivot`: T(pivot) * R * T(-pivot). */
export function rotationAround(pivot: Vec3, rotation: Mat4): Mat4 {
	return multiply(
		multiply(translation(pivot[0], pivot[1], pivot[2]), rotation),
		translation(-pivot[0], -pivot[1], -pivot[2]),
	);
}

export function perspective(
	fovY: number,
	aspect: number,
	near: number,
	far: number,
): Mat4 {
	const f = 1 / Math.tan(fovY / 2);
	const out = new Float32Array(16);
	out[0] = f / aspect;
	out[5] = f;
	out[10] = (far + near) / (near - far);
	out[11] = -1;
	out[14] = (2 * far * near) / (near - far);
	return out;
}

export function lookAt(eye: Vec3, target: Vec3, up: Vec3): Mat4 {
	const forward = normalize(subtract(target, eye));
	const right = normalize(cross(forward, up));
	const trueUp = cross(right, forward);
	const out = new Float32Array(16);
	out[0] = right[0];
	out[1] = trueUp[0];
	out[2] = -forward[0];
	out[3] = 0;
	out[4] = right[1];
	out[5] = trueUp[1];
	out[6] = -forward[1];
	out[7] = 0;
	out[8] = right[2];
	out[9] = trueUp[2];
	out[10] = -forward[2];
	out[11] = 0;
	out[12] = -dot(right, eye);
	out[13] = -dot(trueUp, eye);
	out[14] = dot(forward, eye);
	out[15] = 1;
	return out;
}

/** Upper-left 3x3 of a rigid model-view matrix, valid for normal transform. */
export function normalMatrix(modelView: Mat4): Float32Array {
	return new Float32Array([
		modelView[0],
		modelView[1],
		modelView[2],
		modelView[4],
		modelView[5],
		modelView[6],
		modelView[8],
		modelView[9],
		modelView[10],
	]);
}

function subtract(a: Vec3, b: Vec3): Vec3 {
	return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function dot(a: Vec3, b: Vec3): number {
	return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

function cross(a: Vec3, b: Vec3): Vec3 {
	return [
		a[1] * b[2] - a[2] * b[1],
		a[2] * b[0] - a[0] * b[2],
		a[0] * b[1] - a[1] * b[0],
	];
}

function normalize(v: Vec3): Vec3 {
	const length = Math.hypot(v[0], v[1], v[2]);
	if (length === 0) return [0, 0, 0];
	return [v[0] / length, v[1] / length, v[2] / length];
}
