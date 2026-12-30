import { describe, expect, it } from "vitest";
import {
	identity,
	lookAt,
	type Mat4,
	multiply,
	normalMatrix,
	perspective,
	rotationAround,
	rotationX,
	rotationY,
	rotationZ,
	translation,
	type Vec3,
} from "./math";

function transform(matrix: Mat4, point: Vec3): Vec3 {
	const [x, y, z] = point;
	return [
		matrix[0] * x + matrix[4] * y + matrix[8] * z + matrix[12],
		matrix[1] * x + matrix[5] * y + matrix[9] * z + matrix[13],
		matrix[2] * x + matrix[6] * y + matrix[10] * z + matrix[14],
	];
}

function expectVec(actual: Vec3 | number[], expected: Vec3, digits = 5) {
	expect(actual[0]).toBeCloseTo(expected[0], digits);
	expect(actual[1]).toBeCloseTo(expected[1], digits);
	expect(actual[2]).toBeCloseTo(expected[2], digits);
}

describe("preview math", () => {
	it("multiplies translation and rotation in column-major order", () => {
		const matrix = multiply(translation(1, 2, 3), rotationZ(Math.PI / 2));
		expectVec(transform(matrix, [1, 0, 0]), [1, 3, 3]);
		expectVec(transform(identity(), [4, 5, 6]), [4, 5, 6]);
	});

	it("rotates points around a pivot", () => {
		const matrix = rotationAround([0, 12, 0], rotationX(Math.PI / 2));
		// A point hanging below the pivot swings backward toward -Z.
		expectVec(transform(matrix, [1, 4, 0]), [1, 12, -8]);
	});

	it("rotates left and right arms outward with opposite Z signs", () => {
		const left = transform(rotationZ(Math.PI / 2), [0, -1, 0]);
		const right = transform(rotationZ(-Math.PI / 2), [0, -1, 0]);
		expectVec(left, [1, 0, 0]);
		expectVec(right, [-1, 0, 0]);
	});

	it("looks from the eye toward the target", () => {
		const view = lookAt([0, 0, 10], [0, 0, 0], [0, 1, 0]);
		expectVec(transform(view, [0, 0, 10]), [0, 0, 0]);
		expectVec(transform(view, [0, 0, 0]), [0, 0, -10]);
		// +X stays on the right and +Y stays up.
		expectVec(transform(view, [1, 0, 10]), [1, 0, 0]);
		expectVec(transform(view, [0, 1, 10]), [0, 1, 0]);
	});

	it("keeps rotation matrices rigid so the 3x3 normal transform matches", () => {
		const view = lookAt([6, 8, 12], [0, 4, 0], [0, 1, 0]);
		const modelView = multiply(view, rotationY(0.4));
		const normals = normalMatrix(modelView);
		// The first column of the normal matrix is the linear part's mapping
		// of the unit X axis.
		expectVec(
			[normals[0], normals[1], normals[2]],
			[modelView[0], modelView[1], modelView[2]],
		);
	});

	it("builds a perspective matrix with the expected depth mapping", () => {
		const projection = perspective(Math.PI / 2, 2, 1, 100);
		expect(projection[0]).toBeCloseTo(0.5);
		expect(projection[5]).toBeCloseTo(1);
		expect(projection[11]).toBe(-1);
		const near = transform(projection, [0, 0, -1]);
		const far = transform(projection, [0, 0, -100]);
		// Clip-space Z divided by w (= -z) lands on the NDC depth range.
		expect(near[2] / 1).toBeCloseTo(-1);
		expect(far[2] / 100).toBeCloseTo(1);
	});
});
