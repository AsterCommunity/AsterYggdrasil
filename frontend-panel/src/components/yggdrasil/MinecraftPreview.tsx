import {
	type PointerEvent as ReactPointerEvent,
	useEffect,
	useRef,
	useState,
} from "react";
import { resolveRootUrl } from "@/config/app";
import { cn } from "@/lib/utils";
import type { MinecraftTextureModel } from "@/types/api";
import {
	createSkinRenderer,
	detectWebGLSupport,
	type LoadedPreviewImage,
	loadPreviewTexture,
	type SkinRenderer,
} from "./preview/SkinRenderer";

export type MinecraftPreviewProps = {
	capeUrl?: string | null;
	className?: string;
	emptyDescription?: string;
	emptyTitle?: string;
	failedDescription?: string;
	failedTitle?: string;
	frameClassName?: string;
	label: string;
	model?: MinecraftTextureModel;
	noSkinLabel?: string;
	playerName?: string | null;
	showHeader?: boolean;
	skinUrl?: string | null;
};

type LoadedTextureState = {
	texture: LoadedPreviewImage;
	url: string;
};

type DragState = {
	pointerId: number;
	x: number;
	y: number;
};

/**
 * Interactive 3D Minecraft skin preview. The WebGL stage is rendered by the
 * in-house renderer (no three.js / skinview3d); environments without WebGL
 * fall back to the flat texture stage.
 */
export function MinecraftPreview({
	capeUrl,
	className,
	emptyDescription = "PNG skins render here with rotation and idle animation.",
	emptyTitle = "Upload a skin to preview",
	failedDescription = "The texture URL could not be loaded by the viewer.",
	failedTitle = "Preview failed",
	frameClassName,
	label,
	model = "default",
	noSkinLabel = "No skin texture",
	playerName,
	showHeader = true,
	skinUrl,
}: MinecraftPreviewProps) {
	const resolvedSkinUrl = skinUrl ? resolveRootUrl(skinUrl) : null;
	const resolvedCapeUrl = capeUrl ? resolveRootUrl(capeUrl) : null;
	const previewUrl = resolvedSkinUrl || resolvedCapeUrl || null;
	const hasTexture = previewUrl !== null;

	const [webglSupported] = useState(() => detectWebGLSupport());
	const [webglUnavailable, setWebglUnavailable] = useState(false);
	const useFallback2d = !webglSupported || webglUnavailable;

	const [failedUrl, setFailedUrl] = useState<string | null>(null);
	const [skinLoad, setSkinLoad] = useState<LoadedTextureState | null>(null);
	const [capeLoad, setCapeLoad] = useState<LoadedTextureState | null>(null);
	const [failedSkinUrl, setFailedSkinUrl] = useState<string | null>(null);
	const [failedCapeUrl, setFailedCapeUrl] = useState<string | null>(null);

	const failed = useFallback2d
		? previewUrl !== null && failedUrl === previewUrl
		: resolvedSkinUrl !== null
			? failedSkinUrl === resolvedSkinUrl
			: resolvedCapeUrl !== null && failedCapeUrl === resolvedCapeUrl;
	const showStage = hasTexture && !failed;

	const canvasRef = useRef<HTMLCanvasElement | null>(null);
	const [renderer, setRenderer] = useState<SkinRenderer | null>(null);
	const dragRef = useRef<DragState | null>(null);
	const modelRef = useRef<MinecraftTextureModel>(model);
	modelRef.current = model;

	const activeSkin =
		skinLoad && skinLoad.url === resolvedSkinUrl ? skinLoad.texture : null;
	const activeCape =
		capeLoad && capeLoad.url === resolvedCapeUrl ? capeLoad.texture : null;

	useEffect(() => {
		if (useFallback2d || !resolvedSkinUrl) {
			setSkinLoad(null);
			return;
		}
		let cancelled = false;
		void loadPreviewTexture(resolvedSkinUrl).then(
			(texture) => {
				if (cancelled) return;
				setSkinLoad({ texture, url: resolvedSkinUrl });
				setFailedSkinUrl((current) =>
					current === resolvedSkinUrl ? null : current,
				);
			},
			() => {
				if (cancelled) return;
				setSkinLoad(null);
				setFailedSkinUrl(resolvedSkinUrl);
			},
		);
		return () => {
			cancelled = true;
		};
	}, [useFallback2d, resolvedSkinUrl]);

	useEffect(() => {
		if (useFallback2d || !resolvedCapeUrl) {
			setCapeLoad(null);
			return;
		}
		let cancelled = false;
		void loadPreviewTexture(resolvedCapeUrl).then(
			(texture) => {
				if (cancelled) return;
				setCapeLoad({ texture, url: resolvedCapeUrl });
				setFailedCapeUrl((current) =>
					current === resolvedCapeUrl ? null : current,
				);
			},
			() => {
				if (cancelled) return;
				setCapeLoad(null);
				setFailedCapeUrl(resolvedCapeUrl);
			},
		);
		return () => {
			cancelled = true;
		};
	}, [useFallback2d, resolvedCapeUrl]);

	useEffect(() => {
		if (useFallback2d || !showStage) {
			setRenderer(null);
			return;
		}
		const canvas = canvasRef.current;
		if (!canvas) return;
		const created = createSkinRenderer(canvas, {
			model: modelRef.current,
			onContextLost: () => setWebglUnavailable(true),
		});
		if (!created) {
			setWebglUnavailable(true);
			return;
		}
		setRenderer(created);
		dragRef.current = null;
		created.start();
		const observer = new ResizeObserver(() => created.resize());
		observer.observe(canvas);
		return () => {
			observer.disconnect();
			created.dispose();
			dragRef.current = null;
		};
	}, [useFallback2d, showStage]);

	useEffect(() => {
		renderer?.setModel(model);
	}, [renderer, model]);

	useEffect(() => {
		if (!renderer) return;
		try {
			if (activeSkin) {
				renderer.setSkinTexture(activeSkin);
			} else {
				renderer.clearSkinTexture();
			}
		} catch {
			setWebglUnavailable(true);
		}
	}, [renderer, activeSkin]);

	useEffect(() => {
		if (!renderer) return;
		try {
			if (activeCape) {
				renderer.setCapeTexture(activeCape);
			} else {
				renderer.clearCapeTexture();
			}
		} catch {
			setWebglUnavailable(true);
		}
	}, [renderer, activeCape]);

	const handlePointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
		if (event.pointerType === "mouse" && event.button !== 0) return;
		if (!renderer) return;
		event.currentTarget.setPointerCapture(event.pointerId);
		dragRef.current = {
			pointerId: event.pointerId,
			x: event.clientX,
			y: event.clientY,
		};
		renderer.setDragging(true);
	};

	const handlePointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
		const drag = dragRef.current;
		if (!drag || drag.pointerId !== event.pointerId || !renderer) return;
		renderer.orbitBy(event.clientX - drag.x, event.clientY - drag.y);
		drag.x = event.clientX;
		drag.y = event.clientY;
	};

	const handlePointerEnd = (event: ReactPointerEvent<HTMLCanvasElement>) => {
		const drag = dragRef.current;
		if (!drag || drag.pointerId !== event.pointerId) return;
		dragRef.current = null;
		if (event.currentTarget.hasPointerCapture(event.pointerId)) {
			event.currentTarget.releasePointerCapture(event.pointerId);
		}
		renderer?.setDragging(false);
	};

	return (
		<div className={cn("w-full overflow-hidden rounded-xl bg-card", className)}>
			{showHeader ? (
				<div className="flex min-h-12 flex-col gap-1 border-b border-border/60 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
					<div className="min-w-0">
						<div className="truncate text-sm font-semibold">{label}</div>
						<div className="truncate text-xs text-muted-foreground">
							{playerName || noSkinLabel}
						</div>
					</div>
				</div>
			) : null}
			<div className={cn("relative h-[26rem]", frameClassName)}>
				{/* 中性舞台：不让主题色影响 Minecraft Skin 的真实颜色 */}
				<div
					data-theme-surface="preview-stage"
					aria-hidden="true"
					className="absolute inset-0 bg-secondary"
				/>
				{useFallback2d
					? showStage &&
						previewUrl && (
							<div className="relative grid size-full place-items-center p-6">
								<img
									src={previewUrl}
									alt={playerName || label}
									crossOrigin="anonymous"
									draggable={false}
									className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
									onError={() => setFailedUrl(previewUrl)}
								/>
							</div>
						)
					: showStage && (
							<canvas
								ref={canvasRef}
								role="img"
								aria-label={playerName || label}
								className="relative block size-full cursor-grab touch-none select-none active:cursor-grabbing"
								onPointerDown={handlePointerDown}
								onPointerMove={handlePointerMove}
								onPointerUp={handlePointerEnd}
								onPointerCancel={handlePointerEnd}
							/>
						)}
				{showStage ? null : (
					<div className="absolute inset-0 grid place-items-center p-6 text-center">
						<div className="rounded-xl bg-card/90 px-4 py-3 shadow-sm">
							<div className="text-sm font-semibold">
								{failed ? failedTitle : emptyTitle}
							</div>
							<p className="mt-1 max-w-52 text-xs leading-5 text-muted-foreground">
								{failed ? failedDescription : emptyDescription}
							</p>
						</div>
					</div>
				)}
			</div>
		</div>
	);
}
