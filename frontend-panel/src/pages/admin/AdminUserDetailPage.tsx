import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useParams } from "react-router-dom";
import { UserDetailPanel } from "@/components/admin/admin-users-page/UserDetailPanel";
import { EmptyState } from "@/components/common/EmptyState";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { usePageTitle } from "@/hooks/usePageTitle";
import { getUserDisplayName } from "@/lib/user";
import { adminReturnPathGuards, useAdminReturnTo } from "@/router/returnTo";
import { adminPaths } from "@/router/routePaths";
import { adminUserService } from "@/services/adminService";
import { useAuthStore } from "@/stores/authStore";
import type { AdminUserInfo, UpdateAdminUserRequest } from "@/types/api";

function parseUserId(value: string | undefined) {
	if (!value) return null;
	const id = Number(value);
	if (!Number.isSafeInteger(id) || id <= 0) return null;
	return id;
}

export default function AdminUserDetailPage() {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const params = useParams();
	const userId = parseUserId(params.id);
	const syncCurrentUserFromAdminUser = useAuthStore(
		(state) => state.syncCurrentUserFromAdminUser,
	);
	const [user, setUser] = useState<AdminUserInfo | null>(null);
	const [loading, setLoading] = useState(true);
	const detailPageTitle = user
		? getUserDisplayName(user)
		: t("admin.users.detailTitle");

	usePageTitle(detailPageTitle);

	const { backPath } = useAdminReturnTo({
		allowPath: adminReturnPathGuards.userDetail,
		fallback: adminPaths.users,
	});
	const backToUsers = useCallback(() => {
		void navigate(backPath);
	}, [backPath, navigate]);

	const loadUser = useCallback(async () => {
		if (userId == null) {
			setUser(null);
			setLoading(false);
			return;
		}
		try {
			setLoading(true);
			setUser(await adminUserService.get(userId));
		} catch (error) {
			handleApiError(error);
			setUser(null);
		} finally {
			setLoading(false);
		}
	}, [userId]);

	useEffect(() => {
		void loadUser();
	}, [loadUser]);

	async function updateUser(id: number, data: UpdateAdminUserRequest) {
		const updated = await adminUserService.update(id, data);
		setUser(updated);
		syncCurrentUserFromAdminUser(updated);
	}

	async function revokeUserSessions(id: number) {
		await adminUserService.revokeSessions(id);
		await loadUser();
	}

	return (
		<AppPageShell>
			{loading ? (
				<div className="flex items-center justify-center gap-2 py-16 text-sm text-muted-foreground">
					<Icon name="Spinner" className="size-4 animate-spin" />
					{t("common.loading")}
				</div>
			) : user ? (
				<UserDetailPanel
					user={user}
					onBack={backToUsers}
					onRevokeSessions={revokeUserSessions}
					onUpdate={updateUser}
				/>
			) : (
				<div className="rounded-xl bg-card">
					<EmptyState
						icon={<Icon name="User" className="size-5" />}
						title={t("admin.users.detailNotFoundTitle")}
						description={t("admin.users.detailNotFoundDescription")}
						action={
							<Button type="button" variant="outline" onClick={backToUsers}>
								<Icon name="ArrowLeft" className="mr-2 size-4" />
								{t("admin.users.backToUsers")}
							</Button>
						}
					/>
				</div>
			)}
		</AppPageShell>
	);
}
