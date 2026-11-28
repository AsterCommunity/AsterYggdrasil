import { useEffect, useState } from "react";
import { matchPath, Navigate, Outlet, useLocation } from "react-router-dom";
import { ensureLocaleFilesForArea } from "@/i18n";
import {
	ADMIN_NAV_SCOPE_BY_PATH,
	firstAdminPathForScopes,
} from "@/lib/operatorScopes";
import { Loading } from "@/router/Loading";
import { RouteAccessState } from "@/routes/guards/RouteAccessState";
import { accountPaths, adminPaths } from "@/routes/routePaths";
import { useAuthStore } from "@/stores/authStore";
import type { PermissionId } from "@/types/api";

function scopeForAdminPath(pathname: string): PermissionId | null {
	for (const [pattern, scope] of Object.entries(ADMIN_NAV_SCOPE_BY_PATH)) {
		if (matchPath({ path: pattern, end: true }, pathname)) {
			return scope;
		}
	}
	return null;
}

export function AdminOnlyGate() {
	const location = useLocation();
	const isAdmin = useAuthStore((state) => state.isAdmin);
	const canAccessAdminShell = useAuthStore(
		(state) => state.canAccessAdminShell,
	);
	const operatorScopes = useAuthStore((state) => state.operatorScopes);
	const hasPermissionId = useAuthStore((state) => state.hasPermissionId);
	const mustChangePassword = useAuthStore(
		(state) => state.user?.must_change_password ?? false,
	);
	// Admin locale files are deferred at boot; deep links into /admin wait
	// here so no raw keys flash before the idle warmup reaches them.
	const [localeReady, setLocaleReady] = useState(false);

	useEffect(() => {
		if (!canAccessAdminShell) {
			setLocaleReady(false);
			return;
		}
		let cancelled = false;
		void ensureLocaleFilesForArea("admin")
			.catch(() => undefined)
			.finally(() => {
				if (!cancelled) {
					setLocaleReady(true);
				}
			});
		return () => {
			cancelled = true;
		};
	}, [canAccessAdminShell]);

	if (mustChangePassword) {
		return <Navigate to={accountPaths.forcePasswordChange} replace />;
	}
	if (!canAccessAdminShell) {
		return (
			<RouteAccessState
				actionHref={accountPaths.home}
				actionLabelKey="shell.routeState.adminRequiredAction"
				descriptionKey="shell.routeState.adminRequiredDescription"
				icon="Shield"
				titleKey="shell.routeState.adminRequiredTitle"
			/>
		);
	}
	if (!localeReady) {
		return <Loading />;
	}
	if (!isAdmin) {
		const requestedScope = scopeForAdminPath(location.pathname);
		const fallbackPath = firstAdminPathForScopes(operatorScopes);
		if (
			fallbackPath != null &&
			location.pathname === adminPaths.home &&
			fallbackPath !== location.pathname
		) {
			return <Navigate to={fallbackPath} replace />;
		}
		if (!requestedScope || !hasPermissionId(requestedScope)) {
			return (
				<RouteAccessState
					actionHref={fallbackPath ?? accountPaths.home}
					actionLabelKey="shell.routeState.adminRequiredAction"
					descriptionKey="shell.routeState.adminRequiredDescription"
					icon="Shield"
					titleKey="shell.routeState.adminRequiredTitle"
				/>
			);
		}
	}
	return <Outlet />;
}
