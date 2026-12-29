import {
	type DragEvent,
	type FormEvent,
	type ReactNode,
	useEffect,
	useId,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import { AnimateMeasuredHeight } from "@/components/auth/authAnimations";
import { Button } from "@/components/ui/button";
import {
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
	type DetectedMinecraftTexture,
	detectMinecraftTextureFromFile,
} from "@/lib/minecraftTextureDetection";
import { cn } from "@/lib/utils";
import { useAuthStore } from "@/stores/authStore";
import type { MinecraftTextureModel, MinecraftTextureType } from "@/types/api";

export type TextureUploadFormProps = {
	cancelLabel?: ReactNode;
	description: ReactNode;
	dragActive: boolean;
	file: File | null;
	fileInputId: string;
	model: MinecraftTextureModel;
	name?: string;
	nameLabel?: ReactNode;
	namePlaceholder?: string;
	onCancel: () => void;
	onDragEnter: (event: DragEvent<HTMLLabelElement>) => void;
	onDragLeave: () => void;
	onDrop: (event: DragEvent<HTMLLabelElement>) => void;
	onFileChange: (file: File | null) => void | Promise<void>;
	onModelChange: (model: MinecraftTextureModel) => void;
	onNameChange?: (name: string) => void;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
	onTextureTypeChange: (type: MinecraftTextureType) => void;
	submitDisabled?: boolean;
	submitLabel: ReactNode;
	submitting: boolean;
	submittingLabel: ReactNode;
	textureType: MinecraftTextureType;
	textureTypeLocked?: boolean;
	title: ReactNode;
};

export function TextureUploadForm({
	cancelLabel,
	description,
	dragActive,
	file,
	fileInputId,
	model,
	name,
	nameLabel,
	namePlaceholder,
	onCancel,
	onDragEnter,
	onDragLeave,
	onDrop,
	onFileChange,
	onModelChange,
	onNameChange,
	onSubmit,
	onTextureTypeChange,
	submitDisabled,
	submitLabel,
	submitting,
	submittingLabel,
	textureType,
	textureTypeLocked = false,
	title,
}: TextureUploadFormProps) {
	const { t } = useTranslation();
	const textureQuota = useAuthStore((state) => state.user?.quotas ?? null);
	const textureQuotaReached = textureQuota?.remaining_textures === 0;
	const onModelChangeRef = useRef(onModelChange);
	const [detectedTexture, setDetectedTexture] =
		useState<DetectedMinecraftTexture | null>(null);
	const [previewUrl, setPreviewUrl] = useState<string | null>(null);
	const detectedModel =
		detectedTexture?.textureType === "skin" ? detectedTexture.model : null;

	useEffect(() => {
		onModelChangeRef.current = onModelChange;
	}, [onModelChange]);

	useEffect(() => {
		let cancelled = false;
		setDetectedTexture(null);
		if (!file) return;
		void detectMinecraftTextureFromFile(file).then((detected) => {
			if (cancelled || !detected) return;
			setDetectedTexture(detected);
			if (detected.textureType === "skin" && detected.model) {
				onModelChangeRef.current(detected.model);
			}
		});
		return () => {
			cancelled = true;
		};
	}, [file]);

	useEffect(() => {
		if (!file || typeof URL.createObjectURL !== "function") {
			setPreviewUrl(null);
			return;
		}
		let url: string;
		try {
			url = URL.createObjectURL(file);
		} catch {
			// Environments without a real Blob URL implementation (jsdom) just
			// skip the thumbnail.
			setPreviewUrl(null);
			return;
		}
		setPreviewUrl(url);
		return () => {
			if (typeof URL.revokeObjectURL === "function") {
				URL.revokeObjectURL(url);
			}
		};
	}, [file]);

	return (
		<form className="grid gap-4" onSubmit={onSubmit}>
			<DialogHeader>
				<DialogTitle>{title}</DialogTitle>
				<DialogDescription>{description}</DialogDescription>
			</DialogHeader>
			<div className="grid gap-3">
				{textureTypeLocked ? null : (
					<div className="grid gap-1.5">
						<SegmentedChoiceField
							label={t("profiles.textureType")}
							value={textureType}
							onChange={(next) =>
								onTextureTypeChange(next as MinecraftTextureType)
							}
							options={[
								{ label: t("home.textureTypeSkin"), value: "skin" },
								{ label: t("home.textureTypeCape"), value: "cape" },
							]}
						/>
						{detectedTexture ? (
							<p role="status" className="text-xs text-muted-foreground">
								{t(
									detectedTexture.textureType === "cape"
										? "profiles.textureTypeDetectedCape"
										: "profiles.textureTypeDetectedSkin",
								)}
							</p>
						) : null}
					</div>
				)}
				<AnimateMeasuredHeight>
					<div
						key={textureType}
						className="grid gap-3 animate-in fade-in duration-200 motion-reduce:animate-none"
					>
						{textureType === "skin" ? (
							<div className="grid gap-1.5">
								<SegmentedChoiceField
									label={t("profiles.model")}
									value={model}
									onChange={(next) =>
										onModelChange(next as MinecraftTextureModel)
									}
									options={[
										{ label: t("profiles.defaultModel"), value: "default" },
										{ label: t("profiles.slimModel"), value: "slim" },
									]}
								/>
								{detectedModel ? (
									<p role="status" className="text-xs text-muted-foreground">
										{t(
											detectedModel === "slim"
												? "profiles.modelDetectedSlim"
												: "profiles.modelDetectedDefault",
										)}
									</p>
								) : null}
							</div>
						) : null}
						{textureQuota && textureQuota.max_textures > 0 ? (
							<p
								role="status"
								className={cn(
									"text-xs",
									textureQuotaReached
										? "font-medium text-destructive"
										: "text-muted-foreground",
								)}
							>
								{textureQuotaReached
									? t("wardrobe.quotaReached", {
											used: textureQuota.used_textures,
											max: textureQuota.max_textures,
										})
									: t("wardrobe.quotaRemaining", {
											used: textureQuota.used_textures,
											max: textureQuota.max_textures,
											remaining: textureQuota.remaining_textures ?? 0,
										})}
							</p>
						) : null}
						{onNameChange ? (
							<div className="grid gap-1.5">
								<Label htmlFor={`${fileInputId}-name`}>
									{nameLabel ?? t("wardrobe.textureName")}
								</Label>
								<Input
									id={`${fileInputId}-name`}
									value={name ?? ""}
									maxLength={96}
									placeholder={namePlaceholder}
									onChange={(event) => onNameChange(event.currentTarget.value)}
								/>
							</div>
						) : null}
						<Label
							htmlFor={fileInputId}
							className={cn(
								"grid cursor-pointer place-items-center rounded-lg border border-dashed px-4 py-6 text-center transition-colors",
								"border-primary/45 bg-primary-soft/60 hover:border-primary hover:bg-primary-soft",
								dragActive &&
									"border-primary bg-primary-soft ring-3 ring-primary/20",
								textureQuotaReached && "pointer-events-none opacity-60",
							)}
							onDragEnter={onDragEnter}
							onDragOver={onDragEnter}
							onDragLeave={onDragLeave}
							onDrop={onDrop}
						>
							<Input
								id={fileInputId}
								type="file"
								accept="image/png"
								aria-label={t("profiles.file")}
								disabled={textureQuotaReached}
								className="sr-only"
								onChange={(event) =>
									void onFileChange(event.currentTarget.files?.[0] ?? null)
								}
							/>
							{file ? (
								<span className="flex max-w-full flex-col items-center gap-1 text-sm font-medium">
									{previewUrl ? (
										<img
											src={previewUrl}
											alt={t("profiles.selectedFilePreview")}
											className="h-20 w-20 rounded-lg bg-secondary/70 object-contain p-2 [image-rendering:pixelated]"
										/>
									) : null}
									<span>{t("profiles.selectedFileLabel")}</span>
									<span className="max-w-full break-all font-mono text-xs leading-5 text-foreground/90">
										{file.name}
									</span>
								</span>
							) : (
								<span className="max-w-full text-sm font-medium">
									{dragActive
										? t("profiles.fileDropActiveTitle")
										: t("profiles.fileDropTitle")}
								</span>
							)}
							<span className="mt-1 text-xs text-muted-foreground">
								{dragActive
									? t("profiles.fileDropActiveDescription")
									: t("profiles.fileDropDescription")}
							</span>
						</Label>
					</div>
				</AnimateMeasuredHeight>
			</div>
			<DialogFooter>
				<Button
					type="button"
					variant="outline"
					disabled={submitting}
					onClick={onCancel}
				>
					{cancelLabel ?? t("common.cancel")}
				</Button>
				<Button
					type="submit"
					disabled={
						(submitDisabled ?? (!file || submitting)) || textureQuotaReached
					}
				>
					{submitting ? submittingLabel : submitLabel}
				</Button>
			</DialogFooter>
		</form>
	);
}

function SegmentedChoiceField<T extends string>({
	label,
	onChange,
	options,
	value,
}: {
	label: string;
	onChange: (value: T) => void;
	options: { label: string; value: T }[];
	value: T;
}) {
	const generatedId = useId();

	return (
		<div className="grid gap-1.5">
			<Label>{label}</Label>
			<div
				role="radiogroup"
				aria-label={label}
				className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted/30 p-1"
			>
				{options.map((option) => {
					const active = option.value === value;
					const inputId = `${generatedId}-${option.value}`;
					return (
						<label
							key={option.value}
							htmlFor={inputId}
							className={cn(
								"relative grid h-8 cursor-pointer place-items-center overflow-hidden rounded-md px-3 text-sm font-medium transition-colors has-focus-visible:ring-3 has-focus-visible:ring-ring/35",
								active
									? "bg-primary text-primary-foreground shadow-xs"
									: "text-muted-foreground hover:bg-background/75 hover:text-foreground",
							)}
						>
							<input
								id={inputId}
								type="radio"
								name={generatedId}
								value={option.value}
								checked={active}
								className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
								onChange={() => onChange(option.value)}
							/>
							{option.label}
						</label>
					);
				})}
			</div>
		</div>
	);
}
