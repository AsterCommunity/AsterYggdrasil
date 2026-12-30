import { describe, expect, it } from "vitest";
import {
	buildCapeMesh,
	buildPlayerMeshes,
	isLegacySkinDimensions,
	type PreviewMesh,
	UV_INSET,
} from "./skinGeometry";

function vertex(mesh: PreviewMesh, index: number) {
	const offset = index * 8;
	return {
		normal: [
			mesh.vertices[offset + 3],
			mesh.vertices[offset + 4],
			mesh.vertices[offset + 5],
		],
		position: [
			mesh.vertices[offset],
			mesh.vertices[offset + 1],
			mesh.vertices[offset + 2],
		],
		uv: [mesh.vertices[offset + 6], mesh.vertices[offset + 7]],
	};
}

function bounds(mesh: PreviewMesh) {
	const min = [Infinity, Infinity, Infinity];
	const max = [-Infinity, -Infinity, -Infinity];
	for (let i = 0; i < mesh.vertices.length / 8; i += 1) {
		const { position } = vertex(mesh, i);
		for (let axis = 0; axis < 3; axis += 1) {
			min[axis] = Math.min(min[axis], position[axis]);
			max[axis] = Math.max(max[axis], position[axis]);
		}
	}
	return { max, min };
}

describe("skin geometry", () => {
	it("detects legacy 64x32 sheets", () => {
		expect(isLegacySkinDimensions(64, 32)).toBe(true);
		expect(isLegacySkinDimensions(128, 64)).toBe(true);
		expect(isLegacySkinDimensions(64, 64)).toBe(false);
		expect(isLegacySkinDimensions(128, 128)).toBe(false);
	});

	it("builds six base and six overlay boxes with outward-facing winding", () => {
		const meshes = buildPlayerMeshes("default");
		expect(meshes.map((mesh) => mesh.id)).toEqual([
			"head",
			"body",
			"right-arm",
			"left-arm",
			"right-leg",
			"left-leg",
			"hat",
			"jacket",
			"right-sleeve",
			"left-sleeve",
			"right-pant",
			"left-pant",
		]);
		for (const mesh of meshes) {
			expect(mesh.vertices.length).toBe(24 * 8);
			expect(mesh.indices.length).toBe(36);
			for (let i = 0; i < mesh.vertices.length / 8; i += 1) {
				const { uv } = vertex(mesh, i);
				expect(uv[0]).toBeGreaterThanOrEqual(0);
				expect(uv[0]).toBeLessThanOrEqual(1);
				expect(uv[1]).toBeGreaterThanOrEqual(0);
				expect(uv[1]).toBeLessThanOrEqual(1);
			}
			for (let i = 0; i < mesh.indices.length; i += 3) {
				const a = vertex(mesh, mesh.indices[i]);
				const b = vertex(mesh, mesh.indices[i + 1]);
				const c = vertex(mesh, mesh.indices[i + 2]);
				const edge1 = [
					b.position[0] - a.position[0],
					b.position[1] - a.position[1],
					b.position[2] - a.position[2],
				];
				const edge2 = [
					c.position[0] - a.position[0],
					c.position[1] - a.position[1],
					c.position[2] - a.position[2],
				];
				const cross = [
					edge1[1] * edge2[2] - edge1[2] * edge2[1],
					edge1[2] * edge2[0] - edge1[0] * edge2[2],
					edge1[0] * edge2[1] - edge1[1] * edge2[0],
				];
				const facing =
					cross[0] * a.normal[0] +
					cross[1] * a.normal[1] +
					cross[2] * a.normal[2];
				expect(facing).toBeGreaterThan(0);
			}
		}
	});

	it("maps the head front face to the vanilla UV rectangle", () => {
		const head = buildPlayerMeshes("default").find(
			(mesh) => mesh.id === "head",
		);
		if (!head) throw new Error("missing head mesh");
		const frontUvs = new Set<string>();
		for (let i = 0; i < head.vertices.length / 8; i += 1) {
			const point = vertex(head, i);
			if (point.normal[2] > 0.5) {
				frontUvs.add(`${point.uv[0].toFixed(4)},${point.uv[1].toFixed(4)}`);
			}
		}
		const u0 = (8 + UV_INSET) / 64;
		const u1 = (16 - UV_INSET) / 64;
		expect([...frontUvs].sort()).toEqual(
			[
				`${u0.toFixed(4)},${u1.toFixed(4)}`,
				`${u1.toFixed(4)},${u0.toFixed(4)}`,
				`${u1.toFixed(4)},${u1.toFixed(4)}`,
				`${u0.toFixed(4)},${u0.toFixed(4)}`,
			].sort(),
		);
	});

	it("uses three-pixel arms for slim skins and inflates overlays", () => {
		const defaultMeshes = buildPlayerMeshes("default");
		const slimMeshes = buildPlayerMeshes("slim");
		const defaultArm = defaultMeshes.find((mesh) => mesh.id === "right-arm");
		const slimArm = slimMeshes.find((mesh) => mesh.id === "right-arm");
		const slimSleeve = slimMeshes.find((mesh) => mesh.id === "right-sleeve");
		if (!defaultArm || !slimArm || !slimSleeve) {
			throw new Error("missing arm meshes");
		}
		expect(bounds(defaultArm)).toEqual({
			max: [-4, 12, 2],
			min: [-8, 0, -2],
		});
		expect(bounds(slimArm)).toEqual({
			max: [-4, 12, 2],
			min: [-7, 0, -2],
		});
		expect(bounds(slimSleeve)).toEqual({
			max: [-3.75, 12.25, 2.25],
			min: [-7.25, -0.25, -2.25],
		});
		const hat = slimMeshes.find((mesh) => mesh.id === "hat");
		if (!hat) throw new Error("missing hat mesh");
		expect(bounds(hat)).toEqual({
			max: [4.5, 20.5, 4.5],
			min: [-4.5, 11.5, -4.5],
		});
	});

	it("reuses mirrored right-limb UVs and skips overlays for legacy skins", () => {
		const legacy = buildPlayerMeshes("default", { legacy: true });
		expect(legacy).toHaveLength(6);
		const rightArm = legacy.find((mesh) => mesh.id === "right-arm");
		const leftArm = legacy.find((mesh) => mesh.id === "left-arm");
		if (!rightArm || !leftArm) throw new Error("missing legacy arms");
		const frontOf = (mesh: PreviewMesh) => {
			const uvs: string[] = [];
			for (let i = 0; i < mesh.vertices.length / 8; i += 1) {
				const point = vertex(mesh, i);
				if (point.normal[2] > 0.5) {
					uvs.push(`${point.uv[0].toFixed(4)},${point.uv[1].toFixed(4)}`);
				}
			}
			return uvs.sort();
		};
		expect(frontOf(leftArm)).toEqual(frontOf(rightArm));
		expect(bounds(leftArm).min[0]).toBe(4);
		// The UV corners stay inside the right-arm rectangle after mirroring.
		const rightUvs = new Set(frontOf(rightArm).map((uv) => uv.split(",")[0]));
		expect(rightUvs).toEqual(
			new Set(
				[(44 + UV_INSET) / 64, (48 - UV_INSET) / 64].map((value) =>
					value.toFixed(4),
				),
			),
		);
	});

	it("builds a cape box hanging from the back of the body", () => {
		const cape = buildCapeMesh();
		expect(bounds(cape)).toEqual({
			max: [5, 12, -2],
			min: [-5, -4, -3],
		});
		expect(cape.texture).toBe("cape");
		expect(cape.pivot).toEqual([0, 12, -2]);
		const outerUvs = new Set<string>();
		for (let i = 0; i < cape.vertices.length / 8; i += 1) {
			const point = vertex(cape, i);
			if (point.normal[2] < -0.5) {
				expect(point.position[2]).toBeCloseTo(-3);
				outerUvs.add(`${point.uv[0].toFixed(4)},${point.uv[1].toFixed(4)}`);
			}
		}
		const capeU0 = (1 + UV_INSET) / 64;
		const capeU1 = (11 - UV_INSET) / 64;
		const capeV0 = (1 + UV_INSET) / 32;
		const capeV1 = (17 - UV_INSET) / 32;
		expect(outerUvs).toEqual(
			new Set([
				`${capeU0.toFixed(4)},${capeV1.toFixed(4)}`,
				`${capeU1.toFixed(4)},${capeV1.toFixed(4)}`,
				`${capeU1.toFixed(4)},${capeV0.toFixed(4)}`,
				`${capeU0.toFixed(4)},${capeV0.toFixed(4)}`,
			]),
		);
	});
});
