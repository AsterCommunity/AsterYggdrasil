import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useAuthStore } from "@/stores/authStore";

/**
 * Public-shell view of the shared auth store. Session recovery is owned by
 * the App-level bootstrap, so this hook only reads state and exposes logout.
 */
export function usePublicSession() {
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const logout = useAuthStore((state) => state.logout);
	const user = useAuthStore((state) => state.user);
	const { t } = useTranslation();

	const handleLogout = useCallback(async () => {
		try {
			await logout();
		} catch {
			// Store 已清理本地会话；服务端撤销未确认时如实提示。
			toast.warning(t("shell.logoutIncomplete"));
		}
	}, [logout, t]);

	return {
		isAuthenticated: isAuthenticated && user !== null,
		logout: handleLogout,
		user,
	};
}
