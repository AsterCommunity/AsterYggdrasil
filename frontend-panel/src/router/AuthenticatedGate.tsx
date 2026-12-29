import { useEffect, useState } from "react";
import { Navigate, Outlet, useLocation } from "react-router-dom";
import { AreaLocaleSkeleton } from "@/components/layout/AreaLocaleSkeleton";
import { ensureLocaleFilesForArea } from "@/i18n";
import { Loading } from "@/router/Loading";
import { RouteAccessState } from "@/router/RouteAccessState";
import {
	accountPaths,
	loginPathWithReturn,
	publicPaths,
} from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";

type DeferredLocaleState = "pending" | "ready" | "failed";

/**
 * Pure projection of the auth store for session state: recovery runs once
 * from the App-level bootstrap, so this guard never fires auth requests.
 * Deep links into the account area additionally wait for the deferred
 * account/settings locale files so no raw keys flash on first paint; a
 * failed load shows a retryable error instead of mounting with missing copy.
 */
export function AuthenticatedGate() {
	const location = useLocation();
	const bootstrap = useAuthStore((state) => state.bootstrap);
	const checking = useAuthStore((state) => state.checking);
	const errorCode = useAuthStore((state) => state.errorCode);
	const isAuthStale = useAuthStore((state) => state.isAuthStale);
	const bootOffline = useAuthStore((state) => state.bootOffline);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const mustChangePassword = useAuthStore(
		(state) => state.user?.must_change_password ?? false,
	);
	const accessReviewRequired = useAuthStore(
		(state) => state.accessReviewRequired,
	);
	const [deferredLocaleState, setDeferredLocaleState] =
		useState<DeferredLocaleState>("pending");
	const [localeAttempt, setLocaleAttempt] = useState(0);

	useEffect(() => {
		if (checking) void bootstrap();
	}, [bootstrap, checking]);

	// biome-ignore lint/correctness/useExhaustiveDependencies: localeAttempt is the retry trigger
	useEffect(() => {
		if (!isAuthenticated) {
			setDeferredLocaleState("pending");
			return;
		}
		let cancelled = false;
		setDeferredLocaleState("pending");
		// Idempotent: once loaded for the language this resolves immediately.
		ensureLocaleFilesForArea("account")
			.then(() => {
				if (!cancelled) {
					setDeferredLocaleState("ready");
				}
			})
			.catch(() => {
				if (!cancelled) {
					setDeferredLocaleState("failed");
				}
			});
		return () => {
			cancelled = true;
		};
	}, [isAuthenticated, localeAttempt]);

	if (checking) {
		return <Loading />;
	}
	if (isAuthenticated && deferredLocaleState === "pending") {
		return <AreaLocaleSkeleton />;
	}
	if (isAuthenticated && deferredLocaleState === "failed") {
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
	if (bootOffline) {
		return (
			<RouteAccessState
				actionOnClick={() => void bootstrap()}
				actionLabelKey="shell.routeState.serverUnreachableAction"
				descriptionKey="shell.routeState.serverUnreachableDescription"
				icon="WifiX"
				secondaryActionHref={publicPaths.login}
				secondaryActionLabelKey="shell.routeState.serverUnreachableLogin"
				titleKey="shell.routeState.serverUnreachableTitle"
			/>
		);
	}
	if (
		isAuthStale &&
		(errorCode === "network_error" || errorCode === "request_timeout")
	) {
		return (
			<RouteAccessState
				actionLabelKey="shell.routeState.networkErrorAction"
				actionOnClick={() => void bootstrap()}
				descriptionKey="shell.routeState.networkErrorDescription"
				icon="WifiX"
				titleKey="shell.routeState.networkErrorTitle"
			/>
		);
	}
	if (!isAuthenticated) {
		// Deep links survive sign-in: the login page returns here afterwards.
		return (
			<Navigate
				to={loginPathWithReturn(
					`${location.pathname}${location.search}${location.hash}`,
				)}
				replace
			/>
		);
	}
	// The review comes first: until it is finished the session takes nothing else, the
	// password change an administrator required included.
	if (accessReviewRequired) {
		return location.pathname === accountPaths.accessReview ? (
			<Outlet />
		) : (
			<Navigate to={accountPaths.accessReview} replace />
		);
	}
	if (
		mustChangePassword &&
		location.pathname !== accountPaths.forcePasswordChange
	) {
		return <Navigate to={accountPaths.forcePasswordChange} replace />;
	}
	return <Outlet />;
}
