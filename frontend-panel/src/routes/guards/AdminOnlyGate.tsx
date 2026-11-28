import { useEffect, useState } from "react";
import { matchPath, Navigate, Outlet, useLocation } from "react-router-dom";
import { AreaLocaleSkeleton } from "@/components/layout/AreaLocaleSkeleton";
import { ensureLocaleFilesForArea } from "@/i18n";
import {
	ADMIN_NAV_SCOPE_BY_PATH,
	firstAdminPathForScopes,
} from "@/lib/operatorScopes";
import { RouteAccessState } from "@/routes/guards/RouteAccessState";
import { accountPaths, adminPaths } from "@/routes/routePaths";
import { useAuthStore } from "@/stores/authStore";
import type { PermissionId } from "@/types/api";

type DeferredLocaleState = "pending" | "ready" | "failed";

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
	// here so no raw keys flash before the idle warmup reaches them. A failed
	// load shows a retryable error instead of mounting with missing copy.
	const [localeState, setLocaleState] =
		useState<DeferredLocaleState>("pending");
	const [localeAttempt, setLocaleAttempt] = useState(0);

	// biome-ignore lint/correctness/useExhaustiveDependencies: localeAttempt is the retry trigger
	useEffect(() => {
		if (!canAccessAdminShell) {
			setLocaleState("pending");
			return;
		}
		setLocaleState("pending");
		// Idempotent: once loaded for the language this resolves immediately.
		ensureLocaleFilesForArea("admin")
			.then(() => {
				setLocaleState("ready");
			})
			.catch(() => {
				setLocaleState("failed");
			});
	}, [canAccessAdminShell, localeAttempt]);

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
	if (localeState === "pending") {
		return <AreaLocaleSkeleton />;
	}
	if (localeState === "failed") {
		return (
			<RouteAccessState
				actionLabelKey="shell.routeState.localeLoadFailedRetryAction"
				actionOnClick={() => setLocaleAttempt((attempt) => attempt + 1)}
				descriptionKey="shell.routeState.localeLoadFailedDescription"
				icon="WifiX"
				titleKey="shell.routeState.localeLoadFailedTitle"
			/>
		);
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
