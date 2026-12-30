import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ActionTooltipButton } from "@/components/common/ActionTooltipButton";
import {
	AdminTableCell,
	AdminTableHead,
	AdminTableHeader,
	AdminTableRow,
} from "@/components/common/AdminTable";
import { AdminTableList } from "@/components/common/AdminTableList";
import { ConfirmDialog } from "@/components/common/ConfirmDialog";
import { RefreshButton } from "@/components/common/RefreshButton";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { TooltipProvider } from "@/components/ui/tooltip";
import { handleApiError } from "@/hooks/useApiError";
import { usePageTitle } from "@/hooks/usePageTitle";
import { useResourceQuery } from "@/hooks/useResourceQuery";
import { adminUserGroupService } from "@/services/adminService";
import type { UserGroupInfo } from "@/types/api";

type GroupForm = {
	name: string;
	maxProfiles: string;
	maxTextures: string;
};

const EMPTY_FORM: GroupForm = {
	name: "",
	maxProfiles: "0",
	maxTextures: "0",
};

const GROUP_NAME_MAX_CHARS = 64;

function parseLimit(value: string): number | null {
	const trimmed = value.trim();
	if (!/^\d+$/.test(trimmed)) return null;
	const parsed = Number(trimmed);
	return Number.isSafeInteger(parsed) ? parsed : null;
}

function formFromGroup(group: UserGroupInfo): GroupForm {
	return {
		name: group.name,
		maxProfiles: String(group.max_profiles),
		maxTextures: String(group.max_textures),
	};
}

export default function AdminUserGroupsPage() {
	const { t } = useTranslation();
	const [dialogOpen, setDialogOpen] = useState(false);
	const [editing, setEditing] = useState<UserGroupInfo | null>(null);
	const [form, setForm] = useState<GroupForm>(EMPTY_FORM);
	const [submitting, setSubmitting] = useState(false);
	const [deleting, setDeleting] = useState<UserGroupInfo | null>(null);
	const [deletingBusy, setDeletingBusy] = useState(false);
	usePageTitle(t("admin.users.groups.title"));

	const {
		data: groupsData,
		loading,
		reload: loadGroups,
		setData: setGroups,
	} = useResourceQuery<UserGroupInfo[]>({
		clearOnError: true,
		deps: [],
		load: ({ signal }) => adminUserGroupService.list(signal),
		onError: handleApiError,
	});
	const groups = groupsData ?? [];

	function openCreate() {
		setEditing(null);
		setForm(EMPTY_FORM);
		setDialogOpen(true);
	}

	function openEdit(group: UserGroupInfo) {
		setEditing(group);
		setForm(formFromGroup(group));
		setDialogOpen(true);
	}

	async function submitForm(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const name = form.name.trim();
		if (!name || [...name].length > GROUP_NAME_MAX_CHARS) {
			toast.error(t("admin.users.groups.nameInvalid"));
			return;
		}
		const maxProfiles = parseLimit(form.maxProfiles);
		const maxTextures = parseLimit(form.maxTextures);
		if (maxProfiles == null || maxTextures == null) {
			toast.error(t("admin.users.groups.limitInvalid"));
			return;
		}
		setSubmitting(true);
		try {
			if (editing) {
				const updated = await adminUserGroupService.update(editing.id, {
					name,
					max_profiles: maxProfiles,
					max_textures: maxTextures,
				});
				setGroups((current) =>
					current
						? current.map((group) =>
								group.id === updated.id ? updated : group,
							)
						: current,
				);
				toast.success(t("admin.users.groups.updated"));
			} else {
				await adminUserGroupService.create({
					name,
					max_profiles: maxProfiles,
					max_textures: maxTextures,
				});
				toast.success(t("admin.users.groups.created"));
				await loadGroups();
			}
			setDialogOpen(false);
		} catch (error) {
			handleApiError(error);
		} finally {
			setSubmitting(false);
		}
	}

	async function confirmDelete() {
		if (!deleting) return;
		setDeletingBusy(true);
		try {
			await adminUserGroupService.delete(deleting.id);
			toast.success(t("admin.users.groups.deleted"));
			setDeleting(null);
			await loadGroups();
		} catch (error) {
			handleApiError(error);
		} finally {
			setDeletingBusy(false);
		}
	}

	const formatLimit = (value: number) =>
		value === 0 ? t("admin.users.groups.unlimited") : String(value);

	return (
		<AppPageShell>
			<AdminPageHeader
				title={t("admin.users.groups.title")}
				description={t("admin.users.groups.description")}
				actions={
					<>
						<Button type="button" size="sm" onClick={openCreate}>
							<Icon name="Plus" className="mr-2 size-4" />
							{t("admin.users.groups.create")}
						</Button>
						<RefreshButton
							loading={loading}
							onClick={() => void loadGroups()}
						/>
					</>
				}
			/>
			<AdminTableList
				columns={5}
				loading={loading}
				items={groups}
				emptyTitle={t("admin.users.groups.emptyTitle")}
				emptyDescription={t("admin.users.groups.emptyDescription")}
				emptyIcon={<Icon name="Shield" className="size-5" />}
				emptyAction={
					<Button type="button" size="sm" onClick={openCreate}>
						<Icon name="Plus" className="mr-2 size-4" />
						{t("admin.users.groups.create")}
					</Button>
				}
				headerRow={
					<AdminTableHeader>
						<AdminTableRow className="hover:bg-transparent">
							<AdminTableHead>
								{t("admin.users.groups.table.name")}
							</AdminTableHead>
							<AdminTableHead>
								{t("admin.users.groups.table.maxProfiles")}
							</AdminTableHead>
							<AdminTableHead>
								{t("admin.users.groups.table.maxTextures")}
							</AdminTableHead>
							<AdminTableHead>
								{t("admin.users.groups.table.members")}
							</AdminTableHead>
							<AdminTableHead className="w-32 text-right">
								{t("admin.users.groups.table.actions")}
							</AdminTableHead>
						</AdminTableRow>
					</AdminTableHeader>
				}
				renderRow={(group) => (
					<AdminTableRow
						key={group.id}
						className="cursor-pointer"
						tabIndex={0}
						onClick={() => openEdit(group)}
						onKeyDown={(event) => {
							if (event.key === "Enter" || event.key === " ") {
								event.preventDefault();
								openEdit(group);
							}
						}}
					>
						<AdminTableCell>
							<div className="flex flex-wrap items-center gap-2">
								<span className="font-medium">{group.name}</span>
								{group.is_default ? (
									<Badge variant="outline" className="rounded-md">
										{t("admin.users.groups.defaultBadge")}
									</Badge>
								) : null}
							</div>
						</AdminTableCell>
						<AdminTableCell>{formatLimit(group.max_profiles)}</AdminTableCell>
						<AdminTableCell>{formatLimit(group.max_textures)}</AdminTableCell>
						<AdminTableCell>
							{t("admin.users.groups.memberCount", {
								count: group.member_count,
							})}
						</AdminTableCell>
						<AdminTableCell
							onClick={(event) => event.stopPropagation()}
							onKeyDown={(event) => event.stopPropagation()}
						>
							<div className="flex justify-end gap-1">
								<TooltipProvider delay={100}>
									<ActionTooltipButton
										label={t("admin.users.groups.editAction")}
										onClick={() => openEdit(group)}
									>
										<Icon name="PencilSimple" className="size-4" />
									</ActionTooltipButton>
									{group.is_default ? null : (
										<ActionTooltipButton
											label={t("admin.users.groups.deleteAction")}
											tooltip={
												group.member_count > 0
													? t("admin.users.groups.deleteNotEmptyHint")
													: undefined
											}
											disabled={group.member_count > 0}
											className="text-destructive hover:text-destructive"
											onClick={() => setDeleting(group)}
										>
											<Icon name="Trash" className="size-4" />
										</ActionTooltipButton>
									)}
								</TooltipProvider>
							</div>
						</AdminTableCell>
					</AdminTableRow>
				)}
			/>

			<Dialog open={dialogOpen} onOpenChange={setDialogOpen}>
				<DialogContent keepMounted className="sm:max-w-lg">
					<form onSubmit={submitForm} className="grid gap-4">
						<DialogHeader>
							<DialogTitle>
								{editing
									? t("admin.users.groups.editTitle")
									: t("admin.users.groups.createTitle")}
							</DialogTitle>
							<DialogDescription>
								{t("admin.users.groups.dialogDescription")}
							</DialogDescription>
						</DialogHeader>
						<div className="grid gap-1.5">
							<Label htmlFor="user-group-name">
								{t("admin.users.groups.nameLabel")}
							</Label>
							<Input
								id="user-group-name"
								value={form.name}
								maxLength={GROUP_NAME_MAX_CHARS}
								placeholder={t("admin.users.groups.namePlaceholder")}
								onChange={(event) =>
									setForm((current) => ({
										...current,
										name: event.target.value,
									}))
								}
							/>
						</div>
						<div className="grid gap-4 sm:grid-cols-2">
							<div className="grid gap-1.5">
								<Label htmlFor="user-group-max-profiles">
									{t("admin.users.groups.maxProfilesLabel")}
								</Label>
								<Input
									id="user-group-max-profiles"
									type="number"
									min={0}
									step={1}
									value={form.maxProfiles}
									onChange={(event) =>
										setForm((current) => ({
											...current,
											maxProfiles: event.target.value,
										}))
									}
								/>
							</div>
							<div className="grid gap-1.5">
								<Label htmlFor="user-group-max-textures">
									{t("admin.users.groups.maxTexturesLabel")}
								</Label>
								<Input
									id="user-group-max-textures"
									type="number"
									min={0}
									step={1}
									value={form.maxTextures}
									onChange={(event) =>
										setForm((current) => ({
											...current,
											maxTextures: event.target.value,
										}))
									}
								/>
							</div>
						</div>
						<p className="text-muted-foreground text-xs leading-5">
							{t("admin.users.groups.limitHint")}
						</p>
						<DialogFooter>
							<Button
								type="button"
								variant="outline"
								disabled={submitting}
								onClick={() => setDialogOpen(false)}
							>
								{t("common.cancel")}
							</Button>
							<Button type="submit" disabled={submitting}>
								{submitting ? (
									<Icon name="Spinner" className="mr-2 size-4 animate-spin" />
								) : null}
								{editing
									? t("admin.users.groups.saveAction")
									: t("admin.users.groups.createAction")}
							</Button>
						</DialogFooter>
					</form>
				</DialogContent>
			</Dialog>

			<ConfirmDialog
				open={deleting !== null}
				onOpenChange={(open) => {
					if (!open) setDeleting(null);
				}}
				title={t("admin.users.groups.deleteTitle", {
					name: deleting?.name ?? "",
				})}
				description={t("admin.users.groups.deleteDescription")}
				confirmLabel={t("admin.users.groups.deleteAction")}
				cancelLabel={t("common.cancel")}
				variant="destructive"
				loading={deletingBusy}
				onConfirm={() => void confirmDelete()}
			/>
		</AppPageShell>
	);
}
