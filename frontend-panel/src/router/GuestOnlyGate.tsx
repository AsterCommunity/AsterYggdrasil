import { useEffect } from "react";
import { Navigate, Outlet, useSearchParams } from "react-router-dom";
import { RouteAccessState } from "@/router/RouteAccessState";
import { AuthRouteFallback } from "@/router/RouteFallback";
import {
	accountPaths,
	RETURN_TO_PARAM,
	safeReturnTo,
} from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";

export function GuestOnlyGate() {
	const [searchParams] = useSearchParams();
	const bootstrap = useAuthStore((state) => state.bootstrap);
	const checking = useAuthStore((state) => state.checking);
	const isAuthStale = useAuthStore((state) => state.isAuthStale);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const mustChangePassword = useAuthStore(
		(state) => state.user?.must_change_password ?? false,
	);

	// A cached or stale session must be revalidated before the guest view is
	// trusted; the boot bootstrap already covers the cold path, and this only
	// fires when the store actually holds a session.
	useEffect(() => {
		if (!isAuthenticated && !isAuthStale) return;
		void bootstrap();
	}, [bootstrap, isAuthenticated, isAuthStale]);

	// Only a verified session may leave the login page for `next`; a cached
	// session that is still being revalidated could turn out to be signed out.
	if (
		isAuthenticated &&
		!checking &&
		!isAuthStale &&
		!mustChangePassword &&
		searchParams.has(RETURN_TO_PARAM)
	) {
		return (
			<Navigate to={safeReturnTo(searchParams.get(RETURN_TO_PARAM))} replace />
		);
	}
	if (isAuthenticated) {
		return (
			<RouteAccessState
				actionHref={
					mustChangePassword
						? accountPaths.forcePasswordChange
						: accountPaths.home
				}
				actionLabelKey={
					mustChangePassword
						? "shell.routeState.forcePasswordChangeAction"
						: "shell.routeState.alreadySignedInAction"
				}
				descriptionKey={
					mustChangePassword
						? "shell.routeState.forcePasswordChangeDescription"
						: "shell.routeState.alreadySignedInDescription"
				}
				icon="Lock"
				titleKey={
					mustChangePassword
						? "shell.routeState.forcePasswordChangeTitle"
						: "shell.routeState.alreadySignedInTitle"
				}
			/>
		);
	}
	if (checking && isAuthStale) {
		return <AuthRouteFallback />;
	}
	return <Outlet />;
}
