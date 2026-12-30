import {
	type PointerEvent as ReactPointerEvent,
	useEffect,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { resolveRootUrl } from "@/config/app";
import { cn } from "@/lib/utils";
import type { MinecraftTextureModel } from "@/types/api";
import { MinecraftCapeFace } from "./MinecraftCapeFace";
import {
	PREVIEW_ACTION_NAMES,
	type PreviewActionName,
	type SkinPoseName,
} from "./preview/pose";
import { PreviewShowcaseBackdrop } from "./preview/ShowcaseBackdrop";
import {
	createSkinRenderer,
	detectWebGLSupport,
	type LoadedPreviewImage,
	loadPreviewTexture,
	type SkinRenderer,
} from "./preview/SkinRenderer";

export type MinecraftPreviewVariant = "stage" | "showcase";
export type MinecraftPreviewMotion = "idle" | "static";

export type MinecraftPreviewProps = {
	capeUrl?: string | null;
	className?: string;
	controls?: boolean;
	emptyDescription?: string;
	emptyTitle?: string;
	failedDescription?: string;
	failedTitle?: string;
	frameClassName?: string;
	label: string;
	model?: MinecraftTextureModel;
	motion?: MinecraftPreviewMotion;
	noSkinLabel?: string;
	playerName?: string | null;
	pose?: SkinPoseName;
	showHeader?: boolean;
	skinUrl?: string | null;
	variant?: MinecraftPreviewVariant;
	yaw?: number;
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
	controls = true,
	emptyDescription = "PNG skins render here with rotation and idle animation.",
	emptyTitle = "Upload a skin to preview",
	failedDescription = "The texture URL could not be loaded by the viewer.",
	failedTitle = "Preview failed",
	frameClassName,
	label,
	model = "default",
	motion = "idle",
	noSkinLabel = "No skin texture",
	playerName,
	pose = "stand",
	showHeader = true,
	skinUrl,
	variant = "stage",
	yaw,
}: MinecraftPreviewProps) {
	const { t } = useTranslation();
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
	const [action, setAction] = useState<PreviewActionName>("idle");
	const [paused, setPaused] = useState(false);
	const [rotating, setRotating] = useState(true);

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
	const poseRef = useRef<SkinPoseName>(pose);
	poseRef.current = pose;
	const yawRef = useRef(yaw);
	yawRef.current = yaw;
	const actionRef = useRef<PreviewActionName>(action);
	actionRef.current = action;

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
			action: actionRef.current,
			animated: motion === "idle",
			model: modelRef.current,
			onContextLost: () => setWebglUnavailable(true),
			pose: poseRef.current,
			// Static showcases face the viewer's left by default.
			yaw: yawRef.current ?? (motion === "static" ? Math.PI / 6 : -Math.PI / 6),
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
	}, [useFallback2d, showStage, motion]);

	useEffect(() => {
		renderer?.setModel(model);
	}, [renderer, model]);

	useEffect(() => {
		renderer?.setPose(pose);
	}, [renderer, pose]);

	useEffect(() => {
		renderer?.setAction(action);
	}, [renderer, action]);

	useEffect(() => {
		renderer?.setPaused(paused);
	}, [renderer, paused]);

	useEffect(() => {
		renderer?.setRotating(rotating);
	}, [renderer, rotating]);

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

	const controlsVisible =
		controls && motion === "idle" && showStage && !useFallback2d;
	const actionLabel = t(`profiles.previewActions.${action}`);
	const previewControls = controlsVisible ? (
		<fieldset className="m-0 flex min-w-0 shrink-0 items-center gap-1.5 border-0 p-0">
			<legend className="sr-only">{t("profiles.previewControls")}</legend>
			<Button
				type="button"
				variant="outline"
				size="sm"
				className="h-8 rounded-full px-2.5"
				aria-label={`${t("profiles.previewActionSwitch")}: ${actionLabel}`}
				onClick={() => {
					const index = PREVIEW_ACTION_NAMES.indexOf(action);
					setAction(
						PREVIEW_ACTION_NAMES[(index + 1) % PREVIEW_ACTION_NAMES.length],
					);
				}}
			>
				<Icon name="Repeat" className="size-3.5" />
				<span>{actionLabel}</span>
			</Button>
			<Button
				type="button"
				variant="outline"
				size="icon-sm"
				className={cn(
					"rounded-full",
					rotating ? "text-primary" : "text-muted-foreground",
				)}
				aria-label={
					rotating
						? t("profiles.previewRotationStop")
						: t("profiles.previewRotationStart")
				}
				onClick={() => setRotating((current) => !current)}
			>
				<Icon name="Refresh" className="size-3.5" />
			</Button>
			<Button
				type="button"
				variant="outline"
				size="icon-sm"
				className="rounded-full"
				aria-label={
					paused ? t("profiles.previewResume") : t("profiles.previewPause")
				}
				onClick={() => setPaused((current) => !current)}
			>
				<Icon name={paused ? "Play" : "Pause"} className="size-3.5" />
			</Button>
		</fieldset>
	) : null;

	const interactivityProps =
		motion === "static"
			? {}
			: {
					onPointerCancel: handlePointerEnd,
					onPointerDown: handlePointerDown,
					onPointerMove: handlePointerMove,
					onPointerUp: handlePointerEnd,
				};

	return (
		<div className={cn("w-full overflow-hidden rounded-xl bg-card", className)}>
			{showHeader ? (
				<div className="flex min-h-12 flex-col gap-1 border-b border-border/60 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
					<div className="min-w-0">
						<div className="truncate text-sm font-semibold">{label}</div>
						<div className="truncate text-xs text-muted-foreground">
							{playerName || noSkinLabel}
						</div>
					</div>
					{previewControls}
				</div>
			) : null}
			<div className={cn("relative h-[26rem]", frameClassName)}>
				{variant === "showcase" ? (
					<PreviewShowcaseBackdrop />
				) : (
					/* 中性舞台：不让主题色影响 Minecraft Skin 的真实颜色 */
					<div
						data-theme-surface="preview-stage"
						aria-hidden="true"
						className="absolute inset-0 bg-secondary"
					/>
				)}
				{useFallback2d
					? showStage &&
						previewUrl && (
							<div className="relative grid size-full place-items-center p-6">
								{resolvedSkinUrl ? (
									<img
										src={previewUrl}
										alt={playerName || label}
										crossOrigin="anonymous"
										draggable={false}
										className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
										onError={() => setFailedUrl(previewUrl)}
									/>
								) : (
									<MinecraftCapeFace
										src={previewUrl}
										alt={playerName || label}
										draggable={false}
										className="h-full max-h-full max-w-full"
										onError={() => setFailedUrl(previewUrl)}
									/>
								)}
							</div>
						)
					: showStage && (
							<canvas
								ref={canvasRef}
								role="img"
								aria-label={playerName || label}
								className={cn(
									"relative block size-full select-none",
									motion === "idle" &&
										"cursor-grab touch-none active:cursor-grabbing",
								)}
								{...interactivityProps}
							/>
						)}
				{!showHeader && previewControls ? (
					<div className="absolute right-3 bottom-3 z-20 rounded-full bg-background/70 p-1 backdrop-blur-sm">
						{previewControls}
					</div>
				) : null}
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
