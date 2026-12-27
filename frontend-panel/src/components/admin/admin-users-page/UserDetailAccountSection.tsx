import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";
import type {
	PermissionId,
	UserGroupInfo,
	UserRole,
	UserStatus,
} from "@/types/api";
import {
	AdminScopePolicyNote,
	OperatorScopeSelector,
} from "./OperatorScopeSelector";
import { UserDetailField } from "./UserDetailField";
import { RoleBadge, StatusBadge } from "./UsersTable";

export function UserDetailAccountSection({
	currentGroupName,
	email,
	groupOptions,
	groupId,
	operatorScopes,
	rightsLocked,
	role,
	savingProfile,
	status,
	username,
	onEmailChange,
	onGroupChange,
	onPermissionIdsChange,
	onRoleChange,
	onStatusChange,
	onUsernameChange,
}: {
	currentGroupName: string;
	email: string;
	groupOptions: UserGroupInfo[];
	groupId: number;
	operatorScopes: PermissionId[];
	/** Roles and permissions are the administrators' to change. */
	rightsLocked: boolean;
	role: UserRole;
	savingProfile: boolean;
	status: UserStatus;
	username: string;
	onEmailChange: (value: string) => void;
	onGroupChange: (value: number) => void;
	onPermissionIdsChange: (value: PermissionId[]) => void;
	onRoleChange: (value: UserRole) => void;
	onStatusChange: (value: UserStatus) => void;
	onUsernameChange: (value: string) => void;
}) {
	const { t } = useTranslation();
	return (
		<section className="rounded-lg border border-border/70 bg-background/55 p-4 dark:border-white/10 dark:bg-input/10">
			<div className="mb-4">
				<h3 className="font-medium text-foreground">
					{t("admin.users.accountSection")}
				</h3>
				<p className="mt-1 text-sm text-muted-foreground">
					{t("admin.users.accountSectionDescription")}
				</p>
			</div>
			<div className="grid gap-4 md:grid-cols-2">
				<UserDetailField label={t("admin.users.username")} required>
					<Input
						id="admin-user-detail-username"
						value={username}
						disabled={savingProfile}
						onChange={(event) => onUsernameChange(event.target.value)}
					/>
				</UserDetailField>
				<UserDetailField label={t("admin.users.email")} required>
					<Input
						id="admin-user-detail-email"
						type="email"
						value={email}
						disabled={savingProfile}
						onChange={(event) => onEmailChange(event.target.value)}
					/>
				</UserDetailField>
				<UserDetailField label={t("admin.users.roleLabel")}>
					<Select
						value={role}
						onValueChange={(value) => onRoleChange(value as UserRole)}
					>
						<SelectTrigger
							aria-label={t("admin.users.roleLabel")}
							disabled={savingProfile || rightsLocked}
						>
							<SelectValue>
								{(value: UserRole | null) => (
									<RoleBadge userRole={value ?? "user"} />
								)}
							</SelectValue>
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="user">
								<RoleBadge userRole="user" />
							</SelectItem>
							<SelectItem value="operator">
								<RoleBadge userRole="operator" />
							</SelectItem>
							<SelectItem value="admin">
								<RoleBadge userRole="admin" />
							</SelectItem>
						</SelectContent>
					</Select>
				</UserDetailField>
				<UserDetailField label={t("admin.users.statusLabel")}>
					<Select
						value={status}
						onValueChange={(value) => onStatusChange(value as UserStatus)}
					>
						<SelectTrigger
							aria-label={t("admin.users.statusLabel")}
							disabled={savingProfile}
						>
							<SelectValue>
								{(value: UserStatus | null) => (
									<StatusBadge
										status={value === "disabled" ? "disabled" : "active"}
									/>
								)}
							</SelectValue>
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="active">
								<StatusBadge status="active" />
							</SelectItem>
							<SelectItem value="disabled">
								<StatusBadge status="disabled" />
							</SelectItem>
						</SelectContent>
					</Select>
				</UserDetailField>
				<UserDetailField label={t("admin.users.groupLabel")}>
					<Select
						value={String(groupId)}
						onValueChange={(value) => {
							const next = Number(value);
							if (Number.isSafeInteger(next)) onGroupChange(next);
						}}
					>
						<SelectTrigger
							aria-label={t("admin.users.groupLabel")}
							disabled={savingProfile}
						>
							<SelectValue>
								{(value: string | null) => {
									const selected = groupOptions.find(
										(option) => String(option.id) === value,
									);
									return <span>{selected?.name ?? currentGroupName}</span>;
								}}
							</SelectValue>
						</SelectTrigger>
						<SelectContent>
							{groupOptions.map((option) => (
								<SelectItem key={option.id} value={String(option.id)}>
									{option.name}
								</SelectItem>
							))}
						</SelectContent>
					</Select>
				</UserDetailField>
				{role === "operator" ? (
					<div className="md:col-span-2">
						<OperatorScopeSelector
							disabled={savingProfile || rightsLocked}
							value={operatorScopes}
							onChange={onPermissionIdsChange}
						/>
					</div>
				) : null}
				{role === "admin" ? (
					<div className="md:col-span-2">
						<AdminScopePolicyNote />
					</div>
				) : null}
			</div>
		</section>
	);
}
