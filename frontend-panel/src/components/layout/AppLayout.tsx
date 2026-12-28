import { Suspense, useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { ShellSidebar } from "@/components/shell/ShellSidebar";
import { ShellTopbar } from "@/components/shell/ShellTopbar";
import type { ShellScope } from "@/components/shell/shellNavigation";
import { useAuthRedirectToast } from "@/hooks/useAuthRedirectToast";
import { goToLandingPage } from "@/lib/landing";
import { readStorageItem, STORAGE_KEYS, writeStorageItem } from "@/lib/storage";
import { cn } from "@/lib/utils";
import { AdminRouteFallback, AppRouteFallback } from "@/router/RouteFallback";
import { adminPaths, publicPaths } from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

function getDefaultDesktopSidebarExpanded() {
	if (
		typeof window === "undefined" ||
		typeof window.matchMedia !== "function"
	) {
		return false;
	}

	return window.matchMedia("(min-width: 1280px)").matches;
}

function readStoredDesktopSidebarExpanded() {
	const stored = readStorageItem("local", STORAGE_KEYS.desktopSidebarExpanded);
	if (stored === "true") {
		return true;
	}
	if (stored === "false") {
		return false;
	}

	return null;
}

function writeStoredDesktopSidebarExpanded(expanded: boolean) {
	writeStorageItem(
		"local",
		STORAGE_KEYS.desktopSidebarExpanded,
		String(expanded),
	);
}

function scrollToPageTop(scrollContainer?: HTMLElement | null) {
	if (typeof window === "undefined") {
		return;
	}

	window.scrollTo({ top: 0, left: 0, behavior: "auto" });
	scrollContainer?.scrollTo({ top: 0, left: 0, behavior: "auto" });
}

export function AppLayout({ scope }: { scope?: ShellScope }) {
	const { t } = useTranslation();
	const location = useLocation();
	const navigate = useNavigate();
	const user = useAuthStore((state) => state.user);
	const isAdmin = useAuthStore((state) => state.isAdmin);
	const operatorScopes = useAuthStore((state) => state.operatorScopes);
	const logout = useAuthStore((state) => state.logout);
	const branding = useFrontendConfigStore((state) => state.branding);
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const pathname = location.pathname;
	const hash = location.hash;
	const mainRef = useRef<HTMLElement | null>(null);
	const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);
	const [sidebarView, setSidebarView] = useState<"account" | "admin">(() =>
		pathname.startsWith(adminPaths.home) ? "admin" : "account",
	);
	const [desktopSidebarExpanded, setDesktopSidebarExpanded] = useState(
		() =>
			readStoredDesktopSidebarExpanded() ?? getDefaultDesktopSidebarExpanded(),
	);
	const previousPathnameRef = useRef(pathname);
	const resolvedScope = scope
		? scope
		: pathname.startsWith(adminPaths.home)
			? "admin"
			: "account";
	const isAdminScope = resolvedScope === "admin";

	useAuthRedirectToast();

	const handleMobileSidebarToggle = useCallback(() => {
		setMobileSidebarOpen((current) => !current);
	}, []);

	const handleMobileSidebarClose = useCallback(() => {
		setMobileSidebarOpen(false);
	}, []);

	const handleDesktopSidebarToggle = useCallback(() => {
		setDesktopSidebarExpanded((current) => {
			const next = !current;
			writeStoredDesktopSidebarExpanded(next);
			return next;
		});
	}, []);

	const handleLogout = useCallback(async () => {
		try {
			await logout();
		} catch {
			// 本地会话已被 store 清理；服务端撤销未确认时如实提示。整页跳转会丢掉
			// toast，所以失败时留在 app 内的登录页，让警告保持可见。
			toast.warning(t("shell.logoutIncomplete"));
			navigate(publicPaths.login, { replace: true });
			return;
		}
		toast.success(t("shell.logoutSuccess"));
		goToLandingPage(publicPaths.home);
	}, [logout, navigate, t]);

	useEffect(() => {
		if (previousPathnameRef.current === pathname) {
			return;
		}

		previousPathnameRef.current = pathname;
		setMobileSidebarOpen(false);
		setSidebarView(pathname.startsWith(adminPaths.home) ? "admin" : "account");
		if (!hash) {
			scrollToPageTop(mainRef.current);
		}
	}, [hash, pathname]);

	useEffect(() => {
		if (!mobileSidebarOpen) {
			return;
		}

		const handleKeyDown = (event: KeyboardEvent) => {
			if (event.key === "Escape") {
				setMobileSidebarOpen(false);
			}
		};

		window.addEventListener("keydown", handleKeyDown);
		return () => {
			window.removeEventListener("keydown", handleKeyDown);
		};
	}, [mobileSidebarOpen]);

	return (
		<div
			data-theme-surface="chrome"
			className={cn(
				"app-shell text-foreground",
				isAdminScope
					? "admin-shell h-dvh overflow-hidden"
					: "min-h-dvh bg-background",
			)}
		>
			<div className={cn(isAdminScope ? "flex h-dvh" : "min-h-dvh lg:flex")}>
				<ShellSidebar
					branding={branding}
					desktopCollapsed={!desktopSidebarExpanded}
					isAdmin={isAdmin}
					operatorScopes={operatorScopes}
					textureLibraryEnabled={textureLibraryEnabled}
					mobileOpen={mobileSidebarOpen}
					onMobileClose={handleMobileSidebarClose}
					user={user}
					activeView={sidebarView}
					onViewChange={setSidebarView}
				/>
				<div
					className={cn(
						"min-w-0 lg:flex-1",
						isAdminScope &&
							"flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden",
					)}
				>
					<ShellTopbar
						branding={branding}
						desktopSidebarExpanded={desktopSidebarExpanded}
						fixedShell={isAdminScope}
						isAdminScope={isAdminScope}
						mobileSidebarOpen={mobileSidebarOpen}
						onDesktopSidebarToggle={handleDesktopSidebarToggle}
						onMobileSidebarToggle={handleMobileSidebarToggle}
						onLogout={() => void handleLogout()}
						user={user}
					/>
					<main
						className={cn(
							isAdminScope &&
								"flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden",
						)}
					>
						<div
							className={cn(
								isAdminScope && "flex min-h-0 min-w-0 flex-1 flex-col",
							)}
						>
							<Suspense
								fallback={
									isAdminScope ? <AdminRouteFallback /> : <AppRouteFallback />
								}
							>
								<Outlet />
							</Suspense>
						</div>
					</main>
				</div>
			</div>
		</div>
	);
}
