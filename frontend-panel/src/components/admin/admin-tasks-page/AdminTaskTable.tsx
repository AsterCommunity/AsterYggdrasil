import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
	ADMIN_TABLE_MONO_TEXT_CLASS,
	ADMIN_TABLE_MUTED_TEXT_CLASS,
	AdminTableCell as TableCell,
	AdminTableHead as TableHead,
	AdminTableHeader as TableHeader,
	AdminTableRow as TableRow,
} from "@/components/common/AdminTable";
import { DateTimeText } from "@/components/common/DateTimeText";
import { Button } from "@/components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { useRetainedDialogValue } from "@/hooks/useRetainedDialogValue";
import {
	formatTaskDetail,
	formatTaskKind,
	formatTaskStatusLabel,
	formatTaskStepStatus,
	formatTaskStepTitle,
	formatTaskTitle,
	stepCircleClass,
	stepCircleLabel,
	stepProgressPercent,
	taskExecutionAt,
	taskHasExpandableDetails,
	taskIsCancelable,
	taskStatusBadgeClass,
} from "@/lib/tasks";
import { cn } from "@/lib/utils";
import type { BackgroundTaskStatus, TaskInfo, TaskStepInfo } from "@/types/api";

/** The task actions a row and the detail dialog offer: retry a failure, cancel a live task. */
interface TaskActionProps {
	onCancel: (taskId: number) => void;
	onRetry: (taskId: number) => void;
	pendingTaskId: number | null;
}

interface AdminTaskTableRowProps extends TaskActionProps {
	formatTaskSource: (task: TaskInfo) => ReactNode;
	onOpenDetail: (taskId: number) => void;
	task: TaskInfo;
}

interface AdminTaskDetailDialogProps extends TaskActionProps {
	detailTask: TaskInfo | null;
	formatTaskSource: (task: TaskInfo) => ReactNode;
	onOpenDetailChange: (open: boolean) => void;
}

function TaskStatusBadge({ status }: { status: BackgroundTaskStatus }) {
	const { t } = useTranslation();
	return (
		<span
			className={`inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium ${taskStatusBadgeClass(status)}`}
		>
			{formatTaskStatusLabel(t, status)}
		</span>
	);
}

function progressText(task: TaskInfo) {
	if (task.progress_total > 0) {
		return `${task.progress_percent}% · ${task.progress_current}/${task.progress_total}`;
	}
	return `${task.progress_percent}%`;
}

function TaskProgress({ task }: { task: TaskInfo }) {
	return (
		<div className="grid min-w-28 gap-1.5">
			<div className="h-1.5 overflow-hidden rounded-full bg-muted">
				<div
					className="h-full rounded-full bg-primary transition-[width]"
					style={{
						width: `${Math.max(0, Math.min(100, task.progress_percent))}%`,
					}}
				/>
			</div>
			<span className="text-xs font-medium text-muted-foreground">
				{progressText(task)}
			</span>
		</div>
	);
}

function TaskRetryButton({
	onRetry,
	retrying,
	task,
}: {
	onRetry: (taskId: number) => void;
	retrying: boolean;
	task: TaskInfo;
}) {
	const { t } = useTranslation();

	return (
		<Button
			type="button"
			variant="outline"
			size="sm"
			disabled={!task.can_retry || retrying}
			onClick={(event) => {
				event.stopPropagation();
				onRetry(task.id);
			}}
		>
			<Icon
				name={retrying ? "Spinner" : "Repeat"}
				className={retrying ? "size-4 animate-spin" : "size-4"}
			/>
			{t("admin.tasks.retry")}
		</Button>
	);
}

function TaskCancelButton({
	onCancel,
	pending,
	task,
}: {
	onCancel: (taskId: number) => void;
	pending: boolean;
	task: TaskInfo;
}) {
	const { t } = useTranslation();

	return (
		<Button
			type="button"
			variant="outline"
			size="sm"
			disabled={pending}
			onClick={(event) => {
				event.stopPropagation();
				onCancel(task.id);
			}}
		>
			<Icon
				name={pending ? "Spinner" : "X"}
				className={pending ? "size-4 animate-spin" : "size-4"}
			/>
			{t("admin.tasks.cancel")}
		</Button>
	);
}

/**
 * Retry when the task allows it (a failure that may be retried, or a task set aside because its
 * finish kept failing), cancel for any other queued or running task, and a disabled retry
 * otherwise.
 */
function TaskActionButton({
	onCancel,
	onRetry,
	pendingTaskId,
	task,
}: TaskActionProps & { task: TaskInfo }) {
	const pending = pendingTaskId === task.id;
	return taskIsCancelable(task) && !task.can_retry ? (
		<TaskCancelButton task={task} pending={pending} onCancel={onCancel} />
	) : (
		<TaskRetryButton task={task} retrying={pending} onRetry={onRetry} />
	);
}

/** A task whose stored record this version cannot read, listed where it stands. */
export function AdminUndecodableTaskRow({ id }: { id: number }) {
	const { t } = useTranslation();

	return (
		<TableRow>
			<TableCell colSpan={7}>
				<div className="grid min-w-0 gap-1">
					<span className="truncate text-sm font-medium text-foreground">
						{t("admin.tasks.undecodable", { id })}
					</span>
					<span className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
						{t("admin.tasks.undecodableDetail")}
					</span>
				</div>
			</TableCell>
		</TableRow>
	);
}

function TaskMeta({
	dateTime,
	label,
	value,
}: {
	dateTime?: boolean;
	label: string;
	value: number | string | null | undefined;
}) {
	if (value === null || value === undefined || value === "") {
		return null;
	}
	return (
		<div className="rounded-lg bg-secondary/45 px-3 py-2">
			<div className="text-[11px] font-semibold tracking-normal text-muted-foreground uppercase">
				{label}
			</div>
			<div className="mt-1 truncate text-sm text-foreground">
				{dateTime && typeof value === "string" ? (
					<DateTimeText value={value} />
				) : (
					String(value)
				)}
			</div>
		</div>
	);
}

function TaskSteps({ steps, task }: { steps: TaskStepInfo[]; task: TaskInfo }) {
	const { t } = useTranslation();

	if (steps.length === 0) {
		return null;
	}

	return (
		<section className="space-y-3">
			<h3 className="text-sm font-semibold text-foreground">
				{t("admin.tasks.detail.steps")}
			</h3>
			<div className="space-y-2">
				{steps.map((step, index) => {
					const progress = stepProgressPercent(step);
					return (
						<div
							key={step.key}
							className="grid grid-cols-[2rem_minmax(0,1fr)] gap-3 rounded-lg bg-secondary/45 p-3"
						>
							<div
								className={cn(
									"grid size-8 place-items-center rounded-full border text-xs font-semibold",
									stepCircleClass(step.status),
								)}
							>
								{stepCircleLabel(index, step.status)}
							</div>
							<div className="min-w-0 space-y-2">
								<div className="flex flex-wrap items-start justify-between gap-2">
									<div className="min-w-0">
										<div className="truncate text-sm font-medium text-foreground">
											{formatTaskStepTitle(t, task.kind, step)}
										</div>
										<div className="mt-0.5 text-xs text-muted-foreground">
											{formatTaskStepStatus(t, step.status)}
										</div>
									</div>
									<span className="text-xs font-medium text-muted-foreground">
										{progress}%
									</span>
								</div>
								<div className="h-1.5 overflow-hidden rounded-full bg-muted">
									<div
										className="h-full rounded-full bg-primary transition-[width]"
										style={{ width: `${progress}%` }}
									/>
								</div>
								{step.detail ? (
									<p className="text-xs leading-5 text-muted-foreground">
										{step.detail}
									</p>
								) : null}
								<div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
									{step.started_at ? (
										<span>
											{t("admin.tasks.detail.startedAt")}:{" "}
											<DateTimeText value={step.started_at} />
										</span>
									) : null}
									{step.finished_at ? (
										<span>
											{t("admin.tasks.detail.finishedAt")}:{" "}
											<DateTimeText value={step.finished_at} />
										</span>
									) : null}
								</div>
							</div>
						</div>
					);
				})}
			</div>
		</section>
	);
}

export function AdminTaskTableHeader() {
	const { t } = useTranslation();

	return (
		<TableHeader>
			<TableRow>
				<TableHead className="min-w-[14rem]">
					{t("admin.tasks.table.task")}
				</TableHead>
				<TableHead className="w-[7rem]">{t("common.status")}</TableHead>
				<TableHead className="w-[9rem]">
					{t("admin.tasks.table.progress")}
				</TableHead>
				<TableHead className="w-[9rem]">
					{t("admin.tasks.table.source")}
				</TableHead>
				<TableHead className="w-[9.5rem]">
					{t("admin.tasks.table.updated")}
				</TableHead>
				<TableHead className="w-[22%]">
					{t("admin.tasks.table.detail")}
				</TableHead>
				<TableHead className="w-[7rem] text-right">
					{t("common.actions")}
				</TableHead>
			</TableRow>
		</TableHeader>
	);
}

function isInteractiveRowTarget(target: EventTarget | null) {
	return (
		target instanceof Element &&
		Boolean(target.closest("button, a, input, select, textarea"))
	);
}

export function AdminTaskTableRow({
	formatTaskSource,
	onCancel,
	onOpenDetail,
	onRetry,
	pendingTaskId,
	task,
}: AdminTaskTableRowProps) {
	const { t } = useTranslation();
	const expandable = taskHasExpandableDetails(task);
	const detail = formatTaskDetail(t, task);

	return (
		<TableRow
			className={cn(expandable && "cursor-pointer")}
			role={expandable ? "button" : undefined}
			onClick={(event) => {
				if (!expandable || isInteractiveRowTarget(event.target)) {
					return;
				}
				onOpenDetail(task.id);
			}}
			onKeyDown={(event) => {
				if (!expandable || isInteractiveRowTarget(event.target)) {
					return;
				}
				if (event.key === "Enter" || event.key === " ") {
					event.preventDefault();
					onOpenDetail(task.id);
				}
			}}
			tabIndex={expandable ? 0 : undefined}
		>
			<TableCell>
				<div className="grid min-w-0 gap-1">
					<div className="flex min-w-0 items-center gap-2">
						<span className="truncate text-sm font-medium text-foreground">
							{formatTaskTitle(t, task)}
						</span>
						{expandable ? (
							<Icon
								name="ArrowSquareOut"
								className="size-3.5 shrink-0 text-muted-foreground"
							/>
						) : null}
					</div>
					<span className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
						{formatTaskKind(t, task.kind)}
					</span>
				</div>
			</TableCell>
			<TableCell>
				<TaskStatusBadge status={task.status} />
			</TableCell>
			<TableCell>
				<TaskProgress task={task} />
			</TableCell>
			<TableCell>
				<div className="min-w-0 text-sm">{formatTaskSource(task)}</div>
			</TableCell>
			<TableCell>
				<DateTimeText
					value={taskExecutionAt(task)}
					className="whitespace-nowrap text-xs text-muted-foreground"
				/>
			</TableCell>
			<TableCell>
				<span className="line-clamp-2 text-xs leading-5 text-muted-foreground">
					{detail}
				</span>
			</TableCell>
			<TableCell className="text-right">
				<TaskActionButton
					task={task}
					pendingTaskId={pendingTaskId}
					onCancel={onCancel}
					onRetry={onRetry}
				/>
			</TableCell>
		</TableRow>
	);
}

export function AdminTaskDetailDialog({
	detailTask,
	formatTaskSource,
	onCancel,
	onOpenDetailChange,
	onRetry,
	pendingTaskId,
}: AdminTaskDetailDialogProps) {
	const { t } = useTranslation();
	const { retainedValue: retainedTask, handleOpenChangeComplete } =
		useRetainedDialogValue(detailTask, detailTask !== null);

	return (
		<Dialog
			open={detailTask !== null}
			onOpenChange={onOpenDetailChange}
			onOpenChangeComplete={handleOpenChangeComplete}
		>
			{retainedTask ? (
				<DialogContent
					keepMounted
					id={`admin-task-detail-${retainedTask.id}`}
					className="flex max-h-[min(860px,calc(100dvh-2rem))] flex-col gap-0 overflow-hidden p-0 sm:max-w-[min(920px,calc(100vw-2rem))]"
				>
					<DialogHeader className="shrink-0 border-b border-border/70 px-6 pt-5 pb-4 pr-14 max-lg:px-4 max-lg:pt-4">
						<DialogTitle className="truncate text-lg">
							{formatTaskTitle(t, retainedTask)}
						</DialogTitle>
						<div className="flex flex-wrap items-center gap-2 pt-1 text-xs text-muted-foreground">
							<span className={ADMIN_TABLE_MONO_TEXT_CLASS}>
								#{retainedTask.id}
							</span>
							<span>{formatTaskKind(t, retainedTask.kind)}</span>
							<TaskStatusBadge status={retainedTask.status} />
						</div>
					</DialogHeader>
					<div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-6 py-4 max-lg:px-4">
						<div className="grid gap-3 md:grid-cols-3">
							<div className="rounded-lg bg-secondary/45 px-3 py-2">
								<div className="text-[11px] font-semibold tracking-normal text-muted-foreground uppercase">
									{t("admin.tasks.detail.source")}
								</div>
								<div className="mt-1 truncate text-sm text-foreground">
									{formatTaskSource(retainedTask)}
								</div>
							</div>
							<TaskMeta
								label={t("admin.tasks.detail.createdAt")}
								value={retainedTask.created_at}
								dateTime
							/>
							<TaskMeta
								label={t("admin.tasks.detail.updatedAt")}
								value={retainedTask.updated_at}
								dateTime
							/>
							<TaskMeta
								label={t("admin.tasks.detail.startedAt")}
								value={retainedTask.started_at}
								dateTime
							/>
							<TaskMeta
								label={t("admin.tasks.detail.finishedAt")}
								value={retainedTask.finished_at}
								dateTime
							/>
							<TaskMeta
								label={t("admin.tasks.detail.attempts")}
								value={`${retainedTask.attempt_count}/${retainedTask.max_attempts}`}
							/>
						</div>

						<section className="space-y-2">
							<h3 className="text-sm font-semibold text-foreground">
								{t("admin.tasks.detail.currentState")}
							</h3>
							<div className="rounded-lg bg-secondary/45 p-3 text-sm leading-6 text-muted-foreground">
								{formatTaskDetail(t, retainedTask)}
							</div>
						</section>

						<TaskSteps steps={retainedTask.steps} task={retainedTask} />
					</div>
					{retainedTask.can_retry || taskIsCancelable(retainedTask) ? (
						<DialogFooter className="shrink-0 border-t border-border/70 px-6 py-3 max-lg:px-4">
							<TaskActionButton
								task={retainedTask}
								pendingTaskId={pendingTaskId}
								onCancel={onCancel}
								onRetry={onRetry}
							/>
						</DialogFooter>
					) : null}
				</DialogContent>
			) : null}
		</Dialog>
	);
}
