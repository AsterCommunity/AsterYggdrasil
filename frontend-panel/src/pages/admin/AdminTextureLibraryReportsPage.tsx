import { type FormEvent, useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import {
	ADMIN_TABLE_MUTED_TEXT_CLASS,
	AdminTableCell,
	AdminTableHead,
	AdminTableHeader,
	AdminTableRow,
} from "@/components/common/AdminTable";
import { AdminTableList } from "@/components/common/AdminTableList";
import { DateTimeText } from "@/components/common/DateTimeText";
import { FilterToolbar } from "@/components/common/FilterToolbar";
import { ListPagination } from "@/components/common/ListPagination";
import { RefreshButton } from "@/components/common/RefreshButton";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { Label } from "@/components/ui/label";
import { RetainedDialog } from "@/components/ui/retained-dialog";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { TextureLibraryTextureAvatar } from "@/components/yggdrasil/TextureLibraryTextureAvatar";
import { handleApiError } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import {
	managedEnumField,
	managedPageSizeField,
	useManagedListQueryState,
} from "@/hooks/useManagedListQueryState";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePendingId } from "@/hooks/usePendingId";
import { adminTextureLibraryService } from "@/services/adminService";
import type {
	MinecraftTextureReportReason,
	MinecraftTextureReportStatus,
	TextureReportInfo,
} from "@/types/api";

const REPORT_PAGE_SIZE_OPTIONS = [20, 50, 100] as const;
const DEFAULT_REPORT_PAGE_SIZE = 20;
const ALL_VALUE = "__all__";
const REPORT_REASONS = [
	"inappropriate",
	"offensive",
	"copyright",
	"misleading",
	"broken",
	"spam",
	"other",
] as const satisfies readonly MinecraftTextureReportReason[];
const REPORT_STATUSES = [
	"pending",
	"accepted",
	"rejected",
] as const satisfies readonly MinecraftTextureReportStatus[];
const REPORT_QUERY_SCHEMA = {
	pageSize: managedPageSizeField(
		REPORT_PAGE_SIZE_OPTIONS,
		DEFAULT_REPORT_PAGE_SIZE,
	),
	reason: managedEnumField<FilterValue<MinecraftTextureReportReason>>(
		"reason",
		[ALL_VALUE, ...REPORT_REASONS],
		ALL_VALUE,
	),
	status: managedEnumField<FilterValue<MinecraftTextureReportStatus>>(
		"status",
		[ALL_VALUE, ...REPORT_STATUSES],
		"pending",
	),
};

type ReportPageSize = (typeof REPORT_PAGE_SIZE_OPTIONS)[number];
type FilterValue<T extends string> = T | typeof ALL_VALUE;
type ReportAction = "accept" | "reject";
type ReportsQuery = {
	pageSize: ReportPageSize;
	reason: FilterValue<MinecraftTextureReportReason>;
	status: FilterValue<MinecraftTextureReportStatus>;
};
type ReportCursor = { id: number; value: string };

type ReportDialogState = {
	action: ReportAction;
	report: TextureReportInfo;
};

export default function AdminTextureLibraryReportsPage() {
	const { t } = useTranslation();
	const [searchParams, setSearchParams] = useSearchParams();
	const { query, setQuery } = useManagedListQueryState<ReportsQuery>({
		schema: REPORT_QUERY_SCHEMA,
		searchParams,
		setSearchParams,
	});
	const { pageSize, reason, status } = query;
	const [dialog, setDialog] = useState<ReportDialogState | null>(null);
	const [adminNote, setAdminNote] = useState("");
	const { pendingId: submittingReportId, runWithPending: runReportAction } =
		usePendingId<number>();

	usePageTitle(t("admin.textureLibraryReportsPage.title"));

	const loadReportPage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: ReportCursor | null;
			signal: AbortSignal;
		}) => {
			const page = await adminTextureLibraryService.listReports(
				{
					limit: pageSize,
					after_created_at: cursor?.value,
					after_id: cursor?.id,
					status: status === ALL_VALUE ? undefined : status,
					reason: reason === ALL_VALUE ? undefined : reason,
				},
				signal,
			);
			return {
				items: page.items,
				nextCursor: page.next_cursor ?? null,
				total: page.total,
			};
		},
		[pageSize, reason, status],
	);
	const list = useCursorList<TextureReportInfo, ReportCursor>({
		deps: [pageSize, reason, status],
		loadPage: loadReportPage,
		onError: handleApiError,
	});
	const { setItems } = list;

	const activeFilterCount =
		(status !== "pending" ? 1 : 0) + (reason !== ALL_VALUE ? 1 : 0);
	const pagination = useMemo(
		() => (
			<ListPagination
				total={list.total}
				currentPage={list.currentPage}
				totalPages={list.totalPages}
				pageSize={pageSize}
				pageSizeOptions={REPORT_PAGE_SIZE_OPTIONS}
				prevDisabled={list.prevPageDisabled}
				nextDisabled={list.nextPageDisabled}
				onPrevious={list.goPrevious}
				onNext={list.goNext}
				onPageSizeChange={(next) => {
					// pageSize is a list dep, so the cursor list resets itself.
					setQuery({ pageSize: next });
				}}
			/>
		),
		[list, pageSize, setQuery],
	);

	const openDialog = useCallback(
		(action: ReportAction, report: TextureReportInfo) => {
			setDialog({ action, report });
			setAdminNote(report.admin_note ?? "");
		},
		[],
	);

	function closeDialog() {
		if (submittingReportId !== null) return;
		setDialog(null);
		setAdminNote("");
	}

	async function submitReportAction(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (!dialog) return;
		const action = dialog.action;
		await runReportAction(dialog.report.id, async () => {
			try {
				const updated =
					action === "accept"
						? await adminTextureLibraryService.acceptReport(dialog.report.id, {
								admin_note: adminNote.trim() || null,
							})
						: await adminTextureLibraryService.rejectReport(dialog.report.id, {
								admin_note: adminNote.trim() || null,
							});
				setItems((current) =>
					current.map((report) =>
						report.id === updated.id ? updated : report,
					),
				);
				toast.success(t(`admin.textureLibraryReportsPage.${action}Success`));
				setDialog(null);
				setAdminNote("");
				await list.reload();
			} catch (error) {
				handleApiError(error);
			}
		});
	}

	return (
		<AppPageShell>
			<AdminPageHeader
				title={t("admin.textureLibraryReportsPage.title")}
				description={t("admin.textureLibraryReportsPage.description")}
				actions={
					<RefreshButton
						loading={list.loading}
						onClick={() => void list.reload()}
					/>
				}
				toolbar={
					<FilterToolbar
						activeFilterCount={activeFilterCount}
						onResetFilters={() => {
							setQuery({ reason: ALL_VALUE, status: "pending" });
						}}
					>
						<div className="grid gap-1.5">
							<div className="text-xs font-medium text-muted-foreground">
								{t("admin.textureLibraryReportsPage.statusLabel")}
							</div>
							<ReportSelect
								ariaLabel={t("admin.textureLibraryReportsPage.statusLabel")}
								value={status}
								options={[
									{
										label: t("admin.textureLibraryReportsPage.statusAll"),
										value: ALL_VALUE,
									},
									...REPORT_STATUSES.map((status) => ({
										label: t(
											`admin.textureLibraryReportsPage.status.${status}`,
										),
										value: status,
									})),
								]}
								onChange={(value) => {
									setQuery({
										status: value as FilterValue<MinecraftTextureReportStatus>,
									});
								}}
							/>
						</div>
						<div className="grid gap-1.5">
							<div className="text-xs font-medium text-muted-foreground">
								{t("admin.textureLibraryReportsPage.reasonLabel")}
							</div>
							<ReportSelect
								ariaLabel={t("admin.textureLibraryReportsPage.reasonLabel")}
								value={reason}
								options={[
									{
										label: t("admin.textureLibraryReportsPage.reasonAll"),
										value: ALL_VALUE,
									},
									...REPORT_REASONS.map((reason) => ({
										label: t(
											`admin.textureLibraryReportsPage.reason.${reason}`,
										),
										value: reason,
									})),
								]}
								onChange={(value) => {
									setQuery({
										reason: value as FilterValue<MinecraftTextureReportReason>,
									});
								}}
							/>
						</div>
					</FilterToolbar>
				}
			/>

			<AdminTableList
				columns={7}
				emptyIcon={<Icon name="Flag" className="size-5" />}
				emptyTitle={t("admin.textureLibraryReportsPage.emptyTitle")}
				emptyDescription={t("admin.textureLibraryReportsPage.emptyDescription")}
				filtered={activeFilterCount > 0}
				filteredEmptyTitle={t(
					"admin.textureLibraryReportsPage.filteredEmptyTitle",
				)}
				filteredEmptyDescription={t(
					"admin.textureLibraryReportsPage.filteredEmptyDescription",
				)}
				headerRow={<ReportTableHeader />}
				items={list.items}
				loading={list.loading}
				pagination={pagination}
				renderRow={(report) => (
					<ReportTableRow
						key={report.id}
						report={report}
						loading={submittingReportId === report.id}
						onAccept={() => openDialog("accept", report)}
						onReject={() => openDialog("reject", report)}
					/>
				)}
				rows={8}
			/>

			<ReportActionDialog
				open={dialog !== null}
				dialog={dialog}
				adminNote={adminNote}
				submitting={submittingReportId !== null}
				onClose={closeDialog}
				onNoteChange={setAdminNote}
				onSubmit={submitReportAction}
			/>
		</AppPageShell>
	);
}

function ReportTableHeader() {
	const { t } = useTranslation();
	return (
		<AdminTableHeader>
			<AdminTableRow>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.texture")}
				</AdminTableHead>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.reporter")}
				</AdminTableHead>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.reasonLabel")}
				</AdminTableHead>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.statusLabel")}
				</AdminTableHead>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.createdAt")}
				</AdminTableHead>
				<AdminTableHead>
					{t("admin.textureLibraryReportsPage.handledAt")}
				</AdminTableHead>
				<AdminTableHead className="text-right">
					{t("admin.textureLibraryReportsPage.actions")}
				</AdminTableHead>
			</AdminTableRow>
		</AdminTableHeader>
	);
}

function ReportTableRow({
	loading,
	onAccept,
	onReject,
	report,
}: {
	loading: boolean;
	onAccept: () => void;
	onReject: () => void;
	report: TextureReportInfo;
}) {
	const { t } = useTranslation();
	const pending = report.status === "pending";
	const snapshot = report.texture_snapshot;
	const snapshotTexture = snapshot.image_url
		? {
				id: snapshot.texture_id,
				name: snapshot.display_name ?? snapshot.hash.slice(0, 12),
				texture_type: snapshot.texture_type,
				url: snapshot.image_url,
			}
		: null;
	return (
		<AdminTableRow>
			<AdminTableCell className="min-w-60">
				{report.texture ? (
					<div className="flex min-w-0 items-center gap-3">
						<TextureLibraryTextureAvatar
							texture={report.texture}
							className="size-10"
							testId={`admin-report-texture-preview-${report.id}`}
							imageTestId={`admin-report-texture-preview-image-${report.id}`}
						/>
						<div className="min-w-0">
							<div className="truncate font-medium">{report.texture.name}</div>
							<div className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
								#{report.texture.id} ·{" "}
								{t(`wardrobe.type.${report.texture.texture_type}`)}
							</div>
						</div>
					</div>
				) : (
					<div className="flex min-w-0 items-center gap-3">
						{snapshotTexture ? (
							<TextureLibraryTextureAvatar
								texture={snapshotTexture}
								className="size-10"
								testId={`admin-report-texture-evidence-${report.id}`}
								imageTestId={`admin-report-texture-evidence-image-${report.id}`}
							/>
						) : null}
						<div className="min-w-0">
							<div className="font-medium">
								{t("admin.textureLibraryReportsPage.missingTexture")}
							</div>
							<div className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
								#{report.texture_id} ·{" "}
								{t(`wardrobe.type.${snapshot.texture_type}`)}
							</div>
							<div
								className={`${ADMIN_TABLE_MUTED_TEXT_CLASS} truncate font-mono`}
							>
								{t("admin.textureLibraryReportsPage.snapshotHash")}:{" "}
								{snapshot.hash.slice(0, 12)}…
							</div>
							<div className={`${ADMIN_TABLE_MUTED_TEXT_CLASS} truncate`}>
								{t("admin.textureLibraryReportsPage.snapshotOwner")}:{" "}
								{snapshot.owner?.name ?? `#${snapshot.owner_user_id}`}
							</div>
						</div>
					</div>
				)}
			</AdminTableCell>
			<AdminTableCell>
				<div className="min-w-0">
					<div className="truncate">
						{report.reporter?.name ??
							t("admin.textureLibraryReportsPage.unknownUser")}
					</div>
					<div className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
						{report.reporter?.public_uuid ?? "-"}
					</div>
				</div>
			</AdminTableCell>
			<AdminTableCell>
				<div className="grid gap-1">
					<Badge variant="outline" className="rounded-md">
						{t(`admin.textureLibraryReportsPage.reason.${report.reason}`)}
					</Badge>
					{report.message ? (
						<div className="max-w-64 truncate text-xs text-muted-foreground">
							{report.message}
						</div>
					) : null}
				</div>
			</AdminTableCell>
			<AdminTableCell>
				<ReportStatusBadge status={report.status} />
			</AdminTableCell>
			<AdminTableCell>
				<DateTimeText value={report.created_at} />
			</AdminTableCell>
			<AdminTableCell>
				<DateTimeText value={report.handled_at} />
			</AdminTableCell>
			<AdminTableCell className="text-right">
				<div className="flex justify-end gap-1.5">
					<Button
						type="button"
						size="sm"
						variant="destructive"
						disabled={!pending || loading}
						onClick={onAccept}
					>
						{t("admin.textureLibraryReportsPage.acceptAction")}
					</Button>
					<Button
						type="button"
						size="sm"
						variant="outline"
						disabled={!pending || loading}
						onClick={onReject}
					>
						{t("admin.textureLibraryReportsPage.rejectAction")}
					</Button>
				</div>
			</AdminTableCell>
		</AdminTableRow>
	);
}

function ReportStatusBadge({
	status,
}: {
	status: MinecraftTextureReportStatus;
}) {
	const { t } = useTranslation();
	const variant = status === "accepted" ? "destructive" : "outline";
	return (
		<Badge variant={variant} className="rounded-md">
			{t(`admin.textureLibraryReportsPage.status.${status}`)}
		</Badge>
	);
}

type ReportActionDialogProps = {
	adminNote: string;
	dialog: ReportDialogState | null;
	onClose: () => void;
	onNoteChange: (value: string) => void;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
	open: boolean;
	submitting: boolean;
};

function ReportActionDialog(props: ReportActionDialogProps) {
	return (
		<RetainedDialog
			open={props.open && props.dialog !== null}
			target={props}
			onOpenChange={(nextOpen) => {
				if (!nextOpen) props.onClose();
			}}
			contentProps={{ className: "sm:max-w-lg" }}
		>
			{(target, control) => (
				<ReportActionDialogContent target={target} control={control} />
			)}
		</RetainedDialog>
	);
}

function ReportActionDialogContent({
	target,
	control,
}: {
	target: ReportActionDialogProps;
	control: { onOpenChange: (open: boolean) => void };
}) {
	const { t } = useTranslation();
	const { adminNote, dialog, onNoteChange, onSubmit, submitting } = target;
	return (
		<>
			<DialogHeader>
				<DialogTitle>
					{dialog
						? t(`admin.textureLibraryReportsPage.${dialog.action}Title`)
						: t("admin.textureLibraryReportsPage.reviewTitle")}
				</DialogTitle>
				<DialogDescription
					className={
						dialog?.action === "accept" ? "text-destructive" : undefined
					}
				>
					{dialog?.action === "accept"
						? t("admin.textureLibraryReportsPage.acceptDescription")
						: t("admin.textureLibraryReportsPage.rejectDescription")}
				</DialogDescription>
			</DialogHeader>

			{dialog ? (
				<form
					id="texture-report-action-form"
					className="space-y-3"
					onSubmit={onSubmit}
				>
					<div className="rounded-lg bg-secondary/45 p-3">
						<div className="text-sm font-medium">
							{dialog.report.texture?.name ??
								dialog.report.texture_snapshot.display_name ??
								t("admin.textureLibraryReportsPage.missingTexture")}
						</div>
						<div className="mt-1 text-xs text-muted-foreground">
							{t(
								`admin.textureLibraryReportsPage.reason.${dialog.report.reason}`,
							)}
						</div>
						{dialog.report.message ? (
							<p className="mt-2 text-sm leading-6">{dialog.report.message}</p>
						) : null}
					</div>
					<div className="grid gap-2">
						<Label htmlFor="texture-report-admin-note">
							{t("admin.textureLibraryReportsPage.adminNote")}
						</Label>
						<Textarea
							id="texture-report-admin-note"
							value={adminNote}
							maxLength={512}
							disabled={submitting}
							placeholder={t(
								"admin.textureLibraryReportsPage.adminNotePlaceholder",
							)}
							onChange={(event) => onNoteChange(event.currentTarget.value)}
						/>
					</div>
				</form>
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
					form="texture-report-action-form"
					variant={dialog?.action === "accept" ? "destructive" : "default"}
					disabled={!dialog || submitting}
				>
					{dialog
						? t(`admin.textureLibraryReportsPage.${dialog.action}Action`)
						: t("common.save")}
				</Button>
			</DialogFooter>
		</>
	);
}

function ReportSelect({
	ariaLabel,
	onChange,
	options,
	value,
}: {
	ariaLabel: string;
	onChange: (value: string) => void;
	options: { label: string; value: string }[];
	value: string;
}) {
	return (
		<Select
			items={options}
			value={value}
			onValueChange={(nextValue) => {
				if (nextValue !== null) onChange(nextValue);
			}}
		>
			<SelectTrigger width="full" aria-label={ariaLabel}>
				<SelectValue />
			</SelectTrigger>
			<SelectContent align="start">
				{options.map((option) => (
					<SelectItem key={option.value} value={option.value}>
						{option.label}
					</SelectItem>
				))}
			</SelectContent>
		</Select>
	);
}
