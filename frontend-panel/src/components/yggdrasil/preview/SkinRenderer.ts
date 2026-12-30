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
	type Vec3,
} from "./math";
import {
	computeActionPose,
	type PreviewActionName,
	type PreviewPose,
	SKIN_POSE_PRESETS,
	type SkinPoseName,
} from "./pose";
import {
	buildCapeMesh,
	buildPlayerMeshes,
	isLegacySkinDimensions,
	type PreviewLayer,
	type PreviewMesh,
	type PreviewPart,
	type PreviewTextureKind,
	type SkinArmModel,
} from "./skinGeometry";

export type PreviewTextureSource = {
	image: TexImageSource;
	width: number;
	height: number;
};

export type LoadedPreviewImage = PreviewTextureSource & {
	image: HTMLImageElement;
};

const VERTEX_SHADER = `
attribute vec3 aPosition;
attribute vec3 aNormal;
attribute vec2 aUv;

uniform mat4 uModel;
uniform mat4 uView;
uniform mat4 uProjection;
uniform mat3 uNormalMatrix;

varying vec2 vUv;
varying vec3 vNormal;

void main() {
	vec4 world = uModel * vec4(aPosition, 1.0);
	vec4 viewPosition = uView * world;
	gl_Position = uProjection * viewPosition;
	vUv = aUv;
	vNormal = uNormalMatrix * aNormal;
}
`;

const FRAGMENT_SHADER = `
precision mediump float;

uniform sampler2D uTexture;
uniform float uAlphaCutoff;

varying vec2 vUv;
varying vec3 vNormal;

void main() {
	vec4 sampled = texture2D(uTexture, vUv);
	if (sampled.a < uAlphaCutoff) {
		discard;
	}
	vec3 lightDirection = normalize(vec3(-0.35, 0.7, 0.62));
	float diffuse = max(dot(normalize(vNormal), lightDirection), 0.0);
	float shade = 0.74 + 0.26 * diffuse;
	gl_FragColor = vec4(sampled.rgb * shade, sampled.a);
}
`;

const FIELD_OF_VIEW = (32 * Math.PI) / 180;
const CAMERA_TARGET: Vec3 = [0, 4, 0];
const FRAME_HALF_HEIGHT = 17.5;
const FRAME_HALF_WIDTH = 10;
// The raised wave arm swings outside the normal standing silhouette.
const WAVE_FRAME_HALF_HEIGHT = 17.5;
const WAVE_FRAME_HALF_WIDTH = 18.5;
const CAMERA_MARGIN = 4;
const CAMERA_DEPTH_PADDING = 24;
const INITIAL_YAW = -Math.PI / 6;
const INITIAL_PITCH = 0.08;
const MIN_PITCH = -0.5;
const MAX_PITCH = 0.9;
const YAW_PER_PIXEL = 0.01;
const PITCH_PER_PIXEL = 0.008;
const AUTO_ROTATE_SPEED = 0.22;
const ALPHA_CUTOFF = 0.05;
const MAX_DEVICE_PIXEL_RATIO = 2;
const LAYER_ORDER: Record<PreviewLayer, number> = {
	base: 0,
	overlay: 1,
	cape: 2,
};
const VERTEX_STRIDE = 8 * Float32Array.BYTES_PER_ELEMENT;

type UploadedTexture = {
	texture: WebGLTexture;
};

type DrawMesh = {
	part: PreviewPart;
	layer: PreviewLayer;
	texture: PreviewTextureKind;
	pivot: Vec3;
	indexOffset: number;
	indexCount: number;
};

export type SkinRendererOptions = {
	action?: PreviewActionName;
	model: SkinArmModel;
	pose?: SkinPoseName;
	animated?: boolean;
	yaw?: number;
	onContextLost?: () => void;
};

export function detectWebGLSupport(): boolean {
	if (
		typeof window === "undefined" ||
		typeof document === "undefined" ||
		typeof window.WebGLRenderingContext === "undefined"
	) {
		return false;
	}
	try {
		const probe = document.createElement("canvas");
		const gl = probe.getContext("webgl");
		if (!gl) return false;
		gl.getExtension("WEBGL_lose_context")?.loseContext();
		return true;
	} catch {
		return false;
	}
}

export function loadPreviewTexture(src: string): Promise<LoadedPreviewImage> {
	return new Promise((resolve, reject) => {
		const image = new Image();
		image.crossOrigin = "anonymous";
		image.decoding = "async";
		image.onload = () => {
			if (image.naturalWidth === 0 || image.naturalHeight === 0) {
				reject(new Error("Preview texture has no pixels"));
				return;
			}
			resolve({
				image,
				width: image.naturalWidth,
				height: image.naturalHeight,
			});
		};
		image.onerror = () => {
			reject(new Error("Preview texture failed to load"));
		};
		image.src = src;
	});
}

export class SkinRenderer {
	private readonly canvas: HTMLCanvasElement;
	private readonly gl: WebGLRenderingContext;
	private readonly program: WebGLProgram;
	private readonly positionLocation: number;
	private readonly normalLocation: number;
	private readonly uvLocation: number;
	private readonly modelLocation: WebGLUniformLocation | null;
	private readonly viewLocation: WebGLUniformLocation | null;
	private readonly projectionLocation: WebGLUniformLocation | null;
	private readonly normalMatrixLocation: WebGLUniformLocation | null;
	private readonly textureLocation: WebGLUniformLocation | null;
	private readonly alphaCutoffLocation: WebGLUniformLocation | null;
	private readonly motionQuery: MediaQueryList | null;
	private readonly onMotionChange:
		| ((event: MediaQueryListEvent) => void)
		| null;
	private readonly onContextLost: (() => void) | null;
	private readonly animated: boolean;

	private model: SkinArmModel;
	private pose: SkinPoseName;
	private action: PreviewActionName;
	private paused = false;
	private rotating = true;
	private readonly initialYaw: number;
	private vertexBuffer: WebGLBuffer | null = null;
	private indexBuffer: WebGLBuffer | null = null;
	private draws: DrawMesh[] = [];
	private skinTexture: UploadedTexture | null = null;
	private capeTexture: UploadedTexture | null = null;
	private legacySkin = false;
	private yaw = INITIAL_YAW;
	private pitch = INITIAL_PITCH;
	private elapsed = 0;
	private lastFrame = 0;
	private frameId: number | null = null;
	private dragging = false;
	private reducedMotion = false;
	private started = false;
	private disposed = false;

	constructor(canvas: HTMLCanvasElement, options: SkinRendererOptions) {
		this.canvas = canvas;
		this.model = options.model;
		this.pose = options.pose ?? "stand";
		this.action = options.action ?? "idle";
		this.initialYaw = options.yaw ?? INITIAL_YAW;
		this.yaw = this.initialYaw;
		this.animated = options.animated ?? true;
		this.onContextLost = options.onContextLost ?? null;
		const gl = canvas.getContext("webgl", {
			alpha: true,
			antialias: true,
			depth: true,
		});
		if (!gl) throw new Error("WebGL is unavailable");
		this.gl = gl;

		this.program = createProgram(gl, VERTEX_SHADER, FRAGMENT_SHADER);
		this.positionLocation = requireAttribute(gl, this.program, "aPosition");
		this.normalLocation = requireAttribute(gl, this.program, "aNormal");
		this.uvLocation = requireAttribute(gl, this.program, "aUv");
		this.modelLocation = gl.getUniformLocation(this.program, "uModel");
		this.viewLocation = gl.getUniformLocation(this.program, "uView");
		this.projectionLocation = gl.getUniformLocation(
			this.program,
			"uProjection",
		);
		this.normalMatrixLocation = gl.getUniformLocation(
			this.program,
			"uNormalMatrix",
		);
		this.textureLocation = gl.getUniformLocation(this.program, "uTexture");
		this.alphaCutoffLocation = gl.getUniformLocation(
			this.program,
			"uAlphaCutoff",
		);

		this.motionQuery =
			typeof window.matchMedia === "function"
				? window.matchMedia("(prefers-reduced-motion: reduce)")
				: null;
		this.reducedMotion = this.motionQuery?.matches ?? false;
		this.onMotionChange = (event) => {
			if (!this.animated) return;
			this.reducedMotion = event.matches;
			if (event.matches) {
				this.elapsed = 0;
				this.yaw = this.initialYaw;
				this.pitch = INITIAL_PITCH;
			}
		};
		if (this.animated) {
			this.motionQuery?.addEventListener("change", this.onMotionChange);
		}

		canvas.addEventListener("webglcontextlost", this.handleContextLost);
		this.rebuildGeometry();
		this.resize();
	}

	private handleContextLost = (event: Event) => {
		event.preventDefault();
		if (this.disposed) return;
		this.onContextLost?.();
	};

	setModel(model: SkinArmModel) {
		if (this.disposed || model === this.model) return;
		this.model = model;
		this.rebuildGeometry();
		this.redrawIfStatic();
	}

	setPose(pose: SkinPoseName) {
		if (this.disposed || pose === this.pose) return;
		this.pose = pose;
		this.redrawIfStatic();
	}

	setAction(action: PreviewActionName) {
		if (this.disposed || action === this.action) return;
		this.action = action;
		this.redrawIfStatic();
	}

	setPaused(paused: boolean) {
		if (this.disposed || paused === this.paused) return;
		this.paused = paused;
		this.redrawIfStatic();
	}

	setRotating(rotating: boolean) {
		if (this.disposed || rotating === this.rotating) return;
		this.rotating = rotating;
	}

	setSkinTexture(source: PreviewTextureSource) {
		if (this.disposed) return;
		this.deleteTexture(this.skinTexture);
		this.skinTexture = this.uploadTexture(source.image);
		const legacy = isLegacySkinDimensions(source.width, source.height);
		if (legacy !== this.legacySkin) {
			this.legacySkin = legacy;
			this.rebuildGeometry();
		}
		this.redrawIfStatic();
	}

	clearSkinTexture() {
		if (this.disposed) return;
		this.deleteTexture(this.skinTexture);
		this.skinTexture = null;
		this.redrawIfStatic();
	}

	setCapeTexture(source: PreviewTextureSource) {
		if (this.disposed) return;
		this.deleteTexture(this.capeTexture);
		this.capeTexture = this.uploadTexture(source.image);
		this.redrawIfStatic();
	}

	clearCapeTexture() {
		if (this.disposed) return;
		this.deleteTexture(this.capeTexture);
		this.capeTexture = null;
		this.redrawIfStatic();
	}

	resize() {
		if (this.disposed) return;
		const rect = this.canvas.getBoundingClientRect();
		if (rect.width <= 0 || rect.height <= 0) return;
		const ratio = Math.min(
			typeof window.devicePixelRatio === "number" ? window.devicePixelRatio : 1,
			MAX_DEVICE_PIXEL_RATIO,
		);
		const width = Math.max(1, Math.round(rect.width * ratio));
		const height = Math.max(1, Math.round(rect.height * ratio));
		if (this.canvas.width !== width || this.canvas.height !== height) {
			this.canvas.width = width;
			this.canvas.height = height;
		}
		this.redrawIfStatic();
	}

	setDragging(dragging: boolean) {
		if (!this.animated) return;
		this.dragging = dragging;
	}

	orbitBy(deltaX: number, deltaY: number) {
		if (!this.animated) return;
		this.yaw -= deltaX * YAW_PER_PIXEL;
		this.pitch = clamp(
			this.pitch + deltaY * PITCH_PER_PIXEL,
			MIN_PITCH,
			MAX_PITCH,
		);
	}

	start() {
		if (this.disposed || this.started) return;
		this.started = true;
		if (!this.animated) {
			this.draw();
			return;
		}
		this.lastFrame = performance.now();
		const tick = (now: number) => {
			if (this.disposed) return;
			const delta = Math.min(0.05, Math.max(0, (now - this.lastFrame) / 1000));
			this.lastFrame = now;
			if (!this.reducedMotion && !this.paused) {
				this.elapsed += delta;
				if (!this.dragging && this.rotating) {
					this.yaw += delta * AUTO_ROTATE_SPEED;
				}
			}
			this.draw();
			this.frameId = requestAnimationFrame(tick);
		};
		this.frameId = requestAnimationFrame(tick);
	}

	private redrawIfStatic() {
		if (this.started && !this.animated) {
			this.draw();
		}
	}

	dispose() {
		if (this.disposed) return;
		this.disposed = true;
		if (this.frameId !== null) {
			cancelAnimationFrame(this.frameId);
			this.frameId = null;
		}
		this.canvas.removeEventListener("webglcontextlost", this.handleContextLost);
		if (this.animated && this.motionQuery && this.onMotionChange) {
			this.motionQuery.removeEventListener("change", this.onMotionChange);
		}
		this.deleteTexture(this.skinTexture);
		this.deleteTexture(this.capeTexture);
		this.skinTexture = null;
		this.capeTexture = null;
		this.deleteGeometry();
		this.gl.deleteProgram(this.program);
	}

	private rebuildGeometry() {
		const gl = this.gl;
		this.deleteGeometry();
		const meshes: PreviewMesh[] = [
			...buildPlayerMeshes(this.model, { legacy: this.legacySkin }),
			buildCapeMesh(),
		].sort((left, right) => LAYER_ORDER[left.layer] - LAYER_ORDER[right.layer]);

		let vertexCount = 0;
		let indexCount = 0;
		for (const mesh of meshes) {
			vertexCount += mesh.vertices.length / 8;
			indexCount += mesh.indices.length;
		}
		const vertices = new Float32Array(vertexCount * 8);
		const indices = new Uint16Array(indexCount);
		const draws: DrawMesh[] = [];
		let vertexOffset = 0;
		let indexOffset = 0;
		for (const mesh of meshes) {
			const meshVertexCount = mesh.vertices.length / 8;
			vertices.set(mesh.vertices, vertexOffset * 8);
			for (let i = 0; i < mesh.indices.length; i += 1) {
				indices[indexOffset + i] = mesh.indices[i] + vertexOffset;
			}
			draws.push({
				part: mesh.part,
				layer: mesh.layer,
				texture: mesh.texture,
				pivot: mesh.pivot,
				indexOffset,
				indexCount: mesh.indices.length,
			});
			vertexOffset += meshVertexCount;
			indexOffset += mesh.indices.length;
		}

		this.vertexBuffer = gl.createBuffer();
		this.indexBuffer = gl.createBuffer();
		if (!this.vertexBuffer || !this.indexBuffer) {
			throw new Error("Unable to allocate preview buffers");
		}
		gl.bindBuffer(gl.ARRAY_BUFFER, this.vertexBuffer);
		gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);
		gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indexBuffer);
		gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
		gl.enableVertexAttribArray(this.positionLocation);
		gl.vertexAttribPointer(
			this.positionLocation,
			3,
			gl.FLOAT,
			false,
			VERTEX_STRIDE,
			0,
		);
		gl.enableVertexAttribArray(this.normalLocation);
		gl.vertexAttribPointer(
			this.normalLocation,
			3,
			gl.FLOAT,
			false,
			VERTEX_STRIDE,
			3 * Float32Array.BYTES_PER_ELEMENT,
		);
		gl.enableVertexAttribArray(this.uvLocation);
		gl.vertexAttribPointer(
			this.uvLocation,
			2,
			gl.FLOAT,
			false,
			VERTEX_STRIDE,
			6 * Float32Array.BYTES_PER_ELEMENT,
		);
		this.draws = draws;
	}

	private deleteGeometry() {
		const gl = this.gl;
		if (this.vertexBuffer) gl.deleteBuffer(this.vertexBuffer);
		if (this.indexBuffer) gl.deleteBuffer(this.indexBuffer);
		this.vertexBuffer = null;
		this.indexBuffer = null;
		this.draws = [];
	}

	private uploadTexture(image: TexImageSource): UploadedTexture {
		const gl = this.gl;
		const texture = gl.createTexture();
		if (!texture) throw new Error("Unable to allocate preview texture");
		gl.bindTexture(gl.TEXTURE_2D, texture);
		gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
		gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
		gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
		return { texture };
	}

	private deleteTexture(uploaded: UploadedTexture | null) {
		if (uploaded) this.gl.deleteTexture(uploaded.texture);
	}

	private draw() {
		const gl = this.gl;
		const width = this.canvas.width;
		const height = this.canvas.height;
		if (width <= 0 || height <= 0 || !this.vertexBuffer || !this.indexBuffer) {
			return;
		}
		gl.viewport(0, 0, width, height);
		gl.depthMask(true);
		gl.clearColor(0, 0, 0, 0);
		gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
		if (!this.skinTexture && !this.capeTexture) return;

		gl.enable(gl.DEPTH_TEST);
		gl.depthFunc(gl.LEQUAL);
		gl.enable(gl.BLEND);
		gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
		// Like the backend renderer we keep every face instead of culling
		// backfaces: culling opens background-colored cracks along cuboid
		// seams and around the inflated outer (hat/jacket/sleeve) layers.
		gl.disable(gl.CULL_FACE);
		// biome-ignore lint/correctness/useHookAtTopLevel: WebGL's useProgram is not a React hook
		gl.useProgram(this.program);
		gl.activeTexture(gl.TEXTURE0);
		gl.uniform1i(this.textureLocation, 0);
		gl.uniform1f(this.alphaCutoffLocation, ALPHA_CUTOFF);

		const aspect = width / height;
		const tanHalfFov = Math.tan(FIELD_OF_VIEW / 2);
		const waveFraming = this.animated && this.action === "wave";
		const frameHalfHeight = waveFraming
			? WAVE_FRAME_HALF_HEIGHT
			: FRAME_HALF_HEIGHT;
		const frameHalfWidth = waveFraming
			? WAVE_FRAME_HALF_WIDTH
			: FRAME_HALF_WIDTH;
		const distance =
			Math.max(
				frameHalfHeight / tanHalfFov,
				frameHalfWidth / (tanHalfFov * aspect),
			) + CAMERA_MARGIN;
		// Keep the depth range tight around the model so inflated outer
		// layers stay clearly in front of the base layer.
		const nearPlane = Math.max(0.5, distance - CAMERA_DEPTH_PADDING);
		const farPlane = distance + CAMERA_DEPTH_PADDING;
		const projection = perspective(FIELD_OF_VIEW, aspect, nearPlane, farPlane);
		const cosPitch = Math.cos(this.pitch);
		const eye: Vec3 = [
			CAMERA_TARGET[0] + Math.sin(this.yaw) * cosPitch * distance,
			CAMERA_TARGET[1] + Math.sin(this.pitch) * distance,
			CAMERA_TARGET[2] + Math.cos(this.yaw) * cosPitch * distance,
		];
		const view = lookAt(eye, CAMERA_TARGET, [0, 1, 0]);
		gl.uniformMatrix4fv(this.projectionLocation, false, projection);
		gl.uniformMatrix4fv(this.viewLocation, false, view);

		gl.bindBuffer(gl.ARRAY_BUFFER, this.vertexBuffer);
		gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indexBuffer);

		const pose = this.animated
			? computeActionPose(this.action, this.elapsed, this.reducedMotion)
			: SKIN_POSE_PRESETS[this.pose];
		for (const mesh of this.draws) {
			const activeTexture =
				mesh.texture === "cape" ? this.capeTexture : this.skinTexture;
			if (!activeTexture) continue;
			const model = partMatrix(mesh.part, mesh.pivot, pose);
			const modelView = multiply(view, model);
			gl.uniformMatrix4fv(this.modelLocation, false, model);
			gl.uniformMatrix3fv(
				this.normalMatrixLocation,
				false,
				normalMatrix(modelView),
			);
			gl.bindTexture(gl.TEXTURE_2D, activeTexture.texture);
			// Outer layers join the depth buffer too; otherwise a later
			// overlay (for example the jacket) is only tested against the base
			// layer and paints over an earlier, closer overlay (the hat).
			gl.depthMask(true);
			gl.drawElements(
				gl.TRIANGLES,
				mesh.indexCount,
				gl.UNSIGNED_SHORT,
				mesh.indexOffset * Uint16Array.BYTES_PER_ELEMENT,
			);
		}
	}
}

export function createSkinRenderer(
	canvas: HTMLCanvasElement,
	options: SkinRendererOptions,
): SkinRenderer | null {
	try {
		return new SkinRenderer(canvas, options);
	} catch {
		return null;
	}
}

function partMatrix(part: PreviewPart, pivot: Vec3, pose: PreviewPose): Mat4 {
	switch (part) {
		case "head":
			return rotationAround(
				pivot,
				multiply(
					rotationY(pose.head.y),
					multiply(rotationZ(pose.head.z), rotationX(pose.head.x)),
				),
			);
		case "leftArm":
			return rotationAround(
				pivot,
				multiply(rotationZ(pose.leftArm.z), rotationX(pose.leftArm.x)),
			);
		case "rightArm":
			return rotationAround(
				pivot,
				multiply(rotationZ(pose.rightArm.z), rotationX(pose.rightArm.x)),
			);
		case "leftLeg":
			return rotationAround(
				pivot,
				multiply(rotationZ(pose.leftLeg.z), rotationX(pose.leftLeg.x)),
			);
		case "rightLeg":
			return rotationAround(
				pivot,
				multiply(rotationZ(pose.rightLeg.z), rotationX(pose.rightLeg.x)),
			);
		case "cape":
			return rotationAround(pivot, rotationX(pose.cape.x));
		default:
			return identity();
	}
}

function clamp(value: number, min: number, max: number): number {
	return Math.min(max, Math.max(min, value));
}

function compileShader(
	gl: WebGLRenderingContext,
	type: number,
	source: string,
): WebGLShader {
	const shader = gl.createShader(type);
	if (!shader) throw new Error("Unable to allocate preview shader");
	gl.shaderSource(shader, source);
	gl.compileShader(shader);
	if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
		const log = gl.getShaderInfoLog(shader) ?? "unknown shader error";
		gl.deleteShader(shader);
		throw new Error(`Preview shader failed to compile: ${log}`);
	}
	return shader;
}

function createProgram(
	gl: WebGLRenderingContext,
	vertexSource: string,
	fragmentSource: string,
): WebGLProgram {
	const vertex = compileShader(gl, gl.VERTEX_SHADER, vertexSource);
	const fragment = compileShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
	const program = gl.createProgram();
	if (!program) {
		gl.deleteShader(vertex);
		gl.deleteShader(fragment);
		throw new Error("Unable to allocate preview program");
	}
	gl.attachShader(program, vertex);
	gl.attachShader(program, fragment);
	gl.linkProgram(program);
	gl.deleteShader(vertex);
	gl.deleteShader(fragment);
	if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
		const log = gl.getProgramInfoLog(program) ?? "unknown link error";
		gl.deleteProgram(program);
		throw new Error(`Preview program failed to link: ${log}`);
	}
	return program;
}

function requireAttribute(
	gl: WebGLRenderingContext,
	program: WebGLProgram,
	name: string,
): number {
	const location = gl.getAttribLocation(program, name);
	if (location < 0) throw new Error(`Missing preview attribute: ${name}`);
	return location;
}
