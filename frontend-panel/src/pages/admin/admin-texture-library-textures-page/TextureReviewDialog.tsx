import type { FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { RetainedDialog } from "@/components/ui/retained-dialog";
import { Textarea } from "@/components/ui/textarea";
import type { LibraryTexture, ReviewDialogState } from "./libraryTextureView";
import { textureDisplayName } from "./libraryTextureView";

type TextureReviewDialogProps = {
	onClose: () => void;
	onNoteChange: (value: string) => void;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
	open: boolean;
	reviewDialog: ReviewDialogState | null;
	reviewNote: string;
	/** Resolves the dialog's texture id against the live page state; `null`
	 * means the texture left the page (filter change/reload) and the dialog
	 * renders its closed state. */
	resolveTexture: (textureId: number) => LibraryTexture | null;
	submitting: boolean;
};

type TextureReviewTarget = TextureReviewDialogProps & {
	texture: LibraryTexture | null;
};

export function TextureReviewDialog(props: TextureReviewDialogProps) {
	const texture =
		props.reviewDialog === null
			? null
			: props.resolveTexture(props.reviewDialog.textureId);
	return (
		<RetainedDialog
			open={props.open && texture !== null}
			target={{ ...props, texture }}
			onOpenChange={(nextOpen) => {
				if (!nextOpen) props.onClose();
			}}
			contentProps={{ className: "sm:max-w-lg" }}
		>
			{(target, control) => (
				<TextureReviewDialogContent target={target} control={control} />
			)}
		</RetainedDialog>
	);
}

function TextureReviewDialogContent({
	target,
	control,
}: {
	target: TextureReviewTarget;
	control: { onOpenChange: (open: boolean) => void };
}) {
	const { t } = useTranslation();
	const { reviewDialog, reviewNote, submitting, texture } = target;
	// The dialog pins the round it was opened for. Once the live texture moves
	// to another round, the pinned decision no longer applies; the submit
	// button is disabled and the notice explains why instead of failing
	// silently.
	const roundOutdated =
		texture !== null &&
		reviewDialog !== null &&
		texture.library_round_id !== reviewDialog.roundId;

	return (
		<form className="grid gap-4" onSubmit={target.onSubmit}>
			<DialogHeader>
				<DialogTitle>
					{reviewDialog
						? t(`admin.textureLibraryTexturesPage.${reviewDialog.action}Title`)
						: t("admin.textureLibraryTexturesPage.reviewTitle")}
				</DialogTitle>
				<DialogDescription
					className={
						reviewDialog && reviewDialog.action !== "approve"
							? "text-destructive"
							: undefined
					}
				>
					{reviewDialog
						? t(
								`admin.textureLibraryTexturesPage.${reviewDialog.action}Description`,
								{
									name: texture === null ? "" : textureDisplayName(texture),
								},
							)
						: t("admin.textureLibraryTexturesPage.reviewDescription")}
				</DialogDescription>
			</DialogHeader>
			<div className="grid gap-2">
				<label
					htmlFor="texture-library-review-note"
					className="text-sm font-medium"
				>
					{t("admin.textureLibraryTexturesPage.reviewNote")}
				</label>
				<Textarea
					id="texture-library-review-note"
					value={reviewNote}
					maxLength={500}
					placeholder={t(
						"admin.textureLibraryTexturesPage.reviewNotePlaceholder",
					)}
					onChange={(event) => target.onNoteChange(event.currentTarget.value)}
				/>
				<p className="text-xs text-muted-foreground">
					{reviewDialog?.action === "reject"
						? t("admin.textureLibraryTexturesPage.rejectNoteHint")
						: t("admin.textureLibraryTexturesPage.reviewNoteHint")}
				</p>
			</div>
			{roundOutdated ? (
				<div
					role="alert"
					className="flex items-start gap-2 rounded-md bg-warning/10 px-3 py-2 text-sm text-warning"
				>
					<Icon name="Warning" className="mt-0.5 size-4 shrink-0" />
					<p>{t("admin.textureLibraryTexturesPage.reviewOutdated")}</p>
				</div>
			) : null}
			<DialogFooter>
				<Button
					type="button"
					variant="outline"
					disabled={submitting}
					onClick={() => control.onOpenChange(false)}
				>
					{t("common.cancel")}
				</Button>
				<Button
					type="submit"
					variant={
						reviewDialog?.action === "reject" ? "destructive" : "default"
					}
					disabled={submitting || texture === null || roundOutdated}
				>
					{submitting ? (
						<Icon name="Spinner" className="size-4 animate-spin" />
					) : null}
					{reviewDialog
						? t(`admin.textureLibraryTexturesPage.${reviewDialog.action}Action`)
						: t("common.save")}
				</Button>
			</DialogFooter>
		</form>
	);
}
