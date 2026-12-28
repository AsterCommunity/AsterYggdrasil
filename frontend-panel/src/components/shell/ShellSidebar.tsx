import type {
	FocusEvent as ReactFocusEvent,
	MouseEvent as ReactMouseEvent,
} from "react";
import {
	useCallback,
	useEffect,
	useLayoutEffect,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import { Link, NavLink, useLocation } from "react-router-dom";
import { UserAvatarImage } from "@/components/common/UserAvatarImage";
import { BrandMark } from "@/components/layout/BrandMark";
import {
	getShellNavSections,
	type ShellNavItem,
} from "@/components/shell/shellNavigation";
import { Icon } from "@/components/ui/icon";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "@/components/ui/tooltip";
import type { AppliedBranding } from "@/lib/branding";
import { cn } from "@/lib/utils";
import { accountPaths } from "@/router/routePaths";
import type { AuthUserInfo, PermissionId } from "@/types/api";

export function ShellSidebar({
	branding,
	desktopCollapsed,
	isAdmin,
	operatorScopes,
	textureLibraryEnabled,
	mobileOpen,
	onMobileClose,
	user,
	activeView,
	onViewChange,
}: {
	branding: AppliedBranding;
	desktopCollapsed: boolean;
	isAdmin: boolean;
	operatorScopes: readonly PermissionId[];
	textureLibraryEnabled: boolean;
	mobileOpen: boolean;
	onMobileClose: () => void;
	user?: AuthUserInfo | null;
	/** Which navigation zone the sidebar shows; switching here never navigates. */
	activeView: "account" | "admin";
	onViewChange: (view: "account" | "admin") => void;
}) {
	const { t } = useTranslation();
	const navSections = getShellNavSections({
		isAdmin,
		operatorScopes,
		textureLibraryEnabled,
	});
	const hasAdminView = navSections.some(
		(section) => section.id === "admin" && section.items.length > 0,
	);
	const resolvedView =
		activeView === "admin" && hasAdminView ? "admin" : "account";
	const visibleSections =
		resolvedView === "admin"
			? navSections.filter((section) => section.id === "admin")
			: navSections.filter((section) => section.id !== "admin");

	return (
		<>
			<button
				type="button"
				className={cn(
					"fixed inset-0 z-40 cursor-default bg-black/35 transition-opacity duration-200 ease-out lg:hidden motion-reduce:transition-none",
					mobileOpen ? "opacity-100" : "pointer-events-none opacity-0",
				)}
				aria-label={t("common.close")}
				tabIndex={mobileOpen ? 0 : -1}
				onClick={onMobileClose}
			/>
			<aside
				id="shell-mobile-sidebar"
				data-slot="shell-mobile-drawer"
				data-theme-surface="chrome"
				className={cn(
					"fixed inset-y-0 left-0 z-50 grid h-dvh w-[min(21rem,calc(100vw-2.5rem))] grid-rows-[auto_auto_minmax(0,1fr)_auto] overflow-hidden bg-sidebar text-sidebar-foreground transition-[translate,box-shadow] duration-200 ease-out will-change-transform lg:hidden motion-reduce:transition-none",
					mobileOpen
						? "translate-x-0 shadow-2xl shadow-black/20"
						: "pointer-events-none -translate-x-[calc(100%+1rem)] shadow-none",
				)}
				aria-hidden={!mobileOpen}
				inert={mobileOpen ? undefined : true}
			>
				<ShellSidebarBrand branding={branding} className="min-h-20 pr-14" />
				{hasAdminView ? (
					<ShellSidebarViewSwitch
						activeView={resolvedView}
						collapsed={false}
						onViewChange={onViewChange}
					/>
				) : null}
				<ShellSidebarNavigation
					navSections={visibleSections}
					className="min-h-0 overflow-y-auto px-3 pt-2 pb-4"
					onNavigate={onMobileClose}
				/>
				<ShellSidebarFooter collapsed={false} user={user ?? null} />
				<button
					type="button"
					className="absolute top-4 right-4 inline-flex size-9 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground focus-visible:ring-3 focus-visible:ring-sidebar-ring/30 focus-visible:outline-none"
					aria-label={t("common.close")}
					onClick={onMobileClose}
				>
					<Icon name="X" className="size-4" />
				</button>
			</aside>
			<aside
				data-slot="shell-desktop-sidebar"
				data-theme-surface="chrome"
				data-state={desktopCollapsed ? "collapsed" : "expanded"}
				className={cn(
					"hidden shrink-0 bg-sidebar text-sidebar-foreground transition-[width] duration-200 ease-out lg:sticky lg:top-0 lg:flex lg:h-dvh lg:self-start lg:flex-col lg:overflow-y-auto motion-reduce:transition-none",
					desktopCollapsed ? "lg:w-[6.5rem]" : "lg:w-[16rem]",
				)}
			>
				<ShellSidebarBrand branding={branding} collapsed={desktopCollapsed} />
				{hasAdminView ? (
					<ShellSidebarViewSwitch
						activeView={resolvedView}
						collapsed={desktopCollapsed}
						onViewChange={onViewChange}
					/>
				) : null}
				<ShellSidebarNavigation
					navSections={visibleSections}
					className={cn("flex-1 py-5", desktopCollapsed ? "px-0" : "px-3")}
					collapsed={desktopCollapsed}
				/>
				<ShellSidebarFooter collapsed={desktopCollapsed} user={user ?? null} />
			</aside>
		</>
	);
}

/**
 * Two-zone switcher (mine / admin) shown for administrators and operators.
 * It only changes which navigation zone the sidebar displays; the current
 * page stays exactly where it is until the user picks a link.
 */
function ShellSidebarViewSwitch({
	activeView,
	collapsed,
	onViewChange,
}: {
	activeView: "account" | "admin";
	collapsed: boolean;
	onViewChange: (view: "account" | "admin") => void;
}) {
	const { t } = useTranslation();
	const items = [
		{ id: "account", labelKey: "shell.views.mine", icon: "House" },
		{ id: "admin", labelKey: "shell.views.admin", icon: "Shield" },
	] as const;

	if (collapsed) {
		return (
			<fieldset
				aria-label={t("shell.switchView")}
				className="grid justify-items-center gap-1.5 border-0 px-2 pb-3"
			>
				{items.map((item) => {
					const active = activeView === item.id;
					return (
						<button
							key={item.id}
							type="button"
							aria-label={t(item.labelKey)}
							aria-pressed={active}
							title={t(item.labelKey)}
							onClick={() => onViewChange(item.id)}
							className={cn(
								"grid size-10 place-items-center rounded-xl transition-colors focus-visible:ring-3 focus-visible:ring-sidebar-ring/30 focus-visible:outline-none",
								active
									? "bg-primary-soft text-sidebar-accent-foreground"
									: "text-muted-foreground hover:bg-secondary hover:text-sidebar-foreground",
							)}
						>
							<Icon name={item.icon} className="size-5" />
						</button>
					);
				})}
			</fieldset>
		);
	}

	return (
		<div className="px-4 pb-3">
			<fieldset
				aria-label={t("shell.switchView")}
				className="relative m-0 grid grid-cols-2 rounded-xl bg-secondary p-1"
			>
				{/* 滑块跟随当前分区平移，点击“我的 / 管理”时有明确的方向感 */}
				<span
					aria-hidden="true"
					data-slot="sidebar-view-indicator"
					className={cn(
						"pointer-events-none absolute top-1 bottom-1 left-1 w-[calc(50%-0.25rem)] rounded-lg bg-card transition-transform duration-200 ease-out motion-reduce:transition-none dark:bg-primary-soft",
						activeView === "admin" ? "translate-x-full" : "translate-x-0",
					)}
				/>
				{items.map((item) => {
					const active = activeView === item.id;
					return (
						<button
							key={item.id}
							type="button"
							aria-pressed={active}
							onClick={() => onViewChange(item.id)}
							className={cn(
								"relative z-10 flex min-h-9 items-center justify-center gap-1.5 rounded-lg px-2 text-sm transition-colors duration-150 focus-visible:ring-3 focus-visible:ring-sidebar-ring/30 focus-visible:outline-none motion-reduce:transition-none",
								active
									? "font-semibold text-foreground dark:text-sidebar-accent-foreground"
									: "font-medium text-muted-foreground hover:text-sidebar-foreground",
							)}
						>
							<Icon name={item.icon} className="size-4" />
							<span>{t(item.labelKey)}</span>
						</button>
					);
				})}
			</fieldset>
		</div>
	);
}

export function ShellSidebarBrand({
	branding,
	className,
	collapsed = false,
}: {
	branding: AppliedBranding;
	className?: string;
	collapsed?: boolean;
}) {
	const { t } = useTranslation();

	return (
		<div
			data-theme-surface="chrome"
			className={cn(
				"flex min-h-20 items-center gap-3 transition-[padding] duration-200 ease-out motion-reduce:transition-none",
				collapsed ? "justify-center px-0" : "px-5",
				className,
			)}
		>
			<Link
				reloadDocument
				to="/"
				className={cn(
					"group flex min-w-0 items-center gap-3",
					collapsed && "justify-center gap-0",
				)}
				aria-label={branding.title || t("brand.name")}
			>
				{collapsed ? (
					<img
						src="/favicon.svg"
						alt=""
						className="size-10 shrink-0 object-contain"
					/>
				) : (
					<BrandMark
						branding={branding}
						className="size-9 shrink-0 object-contain"
						wordmarkClassName="h-9 max-w-44"
					/>
				)}
				<span
					className={cn(
						"min-w-0 transition-[opacity,translate] duration-150 ease-out motion-reduce:transition-none",
						collapsed
							? "pointer-events-none w-0 overflow-hidden -translate-x-1 opacity-0"
							: "translate-x-0 opacity-100",
					)}
				>
					<span className="block truncate text-[17px] font-semibold text-sidebar-foreground">
						{branding.title || t("brand.name")}
					</span>
				</span>
			</Link>
		</div>
	);
}

type NavHighlightRect = {
	height: number;
	left: number;
	top: number;
	width: number;
};

function rectRelativeTo(
	element: HTMLElement,
	container: HTMLElement,
): NavHighlightRect {
	const elementRect = element.getBoundingClientRect();
	const containerRect = container.getBoundingClientRect();
	return {
		height: elementRect.height,
		left: elementRect.left - containerRect.left,
		top: elementRect.top - containerRect.top,
		width: elementRect.width,
	};
}

function indicatorStyle(rect: NavHighlightRect | null) {
	if (!rect) {
		return {
			height: 0,
			transform: "translate3d(0px, 0px, 0px)",
			width: 0,
		};
	}
	return {
		height: rect.height,
		transform: `translate3d(${rect.left}px, ${rect.top}px, 0px)`,
		width: rect.width,
	};
}

/**
 * Indicators must appear directly on their item the first time they show;
 * transitions are only enabled after the indicator has been placed once, so
 * later switches between items slide instead of flying in from the origin.
 */
function useIndicatorTransition(visible: boolean) {
	const [transitionEnabled, setTransitionEnabled] = useState(false);

	useEffect(() => {
		if (!visible) {
			setTransitionEnabled(false);
			return;
		}
		if (transitionEnabled) return;
		const enable = () => setTransitionEnabled(true);
		if (typeof requestAnimationFrame === "function") {
			const frameId = requestAnimationFrame(enable);
			return () => cancelAnimationFrame(frameId);
		}
		const timerId = setTimeout(enable, 0);
		return () => clearTimeout(timerId);
	}, [visible, transitionEnabled]);

	return transitionEnabled;
}

export function ShellSidebarNavigation({
	className,
	collapsed = false,
	navSections,
	onNavigate,
}: {
	className?: string;
	collapsed?: boolean;
	navSections: ReturnType<typeof getShellNavSections>;
	onNavigate?: () => void;
}) {
	const { t } = useTranslation();
	const location = useLocation();
	const navRef = useRef<HTMLElement | null>(null);
	const [activeRect, setActiveRect] = useState<NavHighlightRect | null>(null);
	const [hoverRect, setHoverRect] = useState<NavHighlightRect | null>(null);
	const activeTransitionEnabled = useIndicatorTransition(activeRect !== null);
	const hoverTransitionEnabled = useIndicatorTransition(hoverRect !== null);
	const navKey = navSections
		.map(
			(section) =>
				`${section.id}:${section.items.map((item) => item.to).join(",")}`,
		)
		.join("|");

	// biome-ignore lint/correctness/useExhaustiveDependencies: re-measure the active indicator when the route, collapse state or nav items change
	useLayoutEffect(() => {
		const nav = navRef.current;
		if (!nav) return;
		const measure = () => {
			const active = nav.querySelector<HTMLElement>('a[aria-current="page"]');
			setActiveRect(active ? rectRelativeTo(active, nav) : null);
		};
		measure();
		window.addEventListener("resize", measure);
		const observer =
			typeof ResizeObserver === "undefined"
				? null
				: new ResizeObserver(measure);
		observer?.observe(nav);
		return () => {
			window.removeEventListener("resize", measure);
			observer?.disconnect();
		};
	}, [location.pathname, collapsed, navKey]);

	const handleHover = useCallback(
		(event: ReactMouseEvent<HTMLElement> | ReactFocusEvent<HTMLElement>) => {
			const nav = navRef.current;
			if (!nav) return;
			setHoverRect(rectRelativeTo(event.currentTarget, nav));
		},
		[],
	);

	return (
		<TooltipProvider delay={100}>
			<nav
				ref={navRef}
				aria-label={t("shell.navigationTitle")}
				onMouseLeave={() => setHoverRect(null)}
				className={cn(
					"relative flex flex-col gap-7",
					collapsed && "items-center",
					className,
				)}
			>
				{/* 悬停阴影块：跟随鼠标在条目间平移，带柔和投影 */}
				<span
					aria-hidden="true"
					data-slot="sidebar-hover-indicator"
					className={cn(
						"pointer-events-none absolute top-0 left-0 rounded-xl bg-sidebar-accent/55 duration-200 ease-out motion-reduce:transition-none",
						hoverRect && hoverTransitionEnabled
							? "transition-[transform,width,height,opacity]"
							: "transition-none",
						hoverRect ? "opacity-100" : "opacity-0",
					)}
					style={indicatorStyle(hoverRect)}
				/>
				{/* 当前项高亮块：路由切换/点击后在条目间平滑移动 */}
				<span
					aria-hidden="true"
					data-slot="sidebar-active-indicator"
					className={cn(
						"pointer-events-none absolute top-0 left-0 rounded-xl bg-sidebar-accent duration-200 ease-out motion-reduce:transition-none",
						activeRect && activeTransitionEnabled
							? "transition-[transform,width,height,opacity]"
							: "transition-none",
						activeRect ? "opacity-100" : "opacity-0",
					)}
					style={indicatorStyle(activeRect)}
				/>
				{navSections.map((section) => (
					<div
						key={section.id}
						className={cn(
							"relative z-10 grid gap-1.5",
							collapsed && "justify-items-center",
						)}
					>
						{section.id === "admin" ? null : (
							<div
								className={cn(
									"px-3 pb-1 text-[11px] font-semibold tracking-[0.14em] text-muted-foreground/85 uppercase",
									collapsed && "sr-only",
								)}
							>
								{t(section.labelKey)}
							</div>
						)}
						{section.items.map((item) => (
							<ShellSidebarNavLink
								key={item.to}
								item={item}
								label={t(item.labelKey)}
								onNavigate={onNavigate}
								onHover={handleHover}
								collapsed={collapsed}
							/>
						))}
					</div>
				))}
			</nav>
		</TooltipProvider>
	);
}

export function ShellSidebarNavLink({
	collapsed = false,
	item,
	label,
	onHover,
	onNavigate,
}: {
	collapsed?: boolean;
	item: ShellNavItem;
	label: string;
	onHover?: (
		event: ReactMouseEvent<HTMLElement> | ReactFocusEvent<HTMLElement>,
	) => void;
	onNavigate?: () => void;
}) {
	const link = (
		<NavLink
			to={item.to}
			end={item.end}
			reloadDocument={item.reloadDocument}
			aria-label={label}
			onFocus={(event) => {
				void item.preload?.();
				onHover?.(event);
			}}
			onMouseEnter={(event) => {
				void item.preload?.();
				onHover?.(event);
			}}
			onClick={onNavigate}
			className={({ isActive }) =>
				cn(
					"relative z-10 flex min-h-11 items-center rounded-xl text-sm font-medium transition-colors duration-150 ease-out focus-visible:ring-3 focus-visible:ring-sidebar-ring/30 focus-visible:outline-none motion-reduce:transition-none",
					collapsed
						? "mx-auto size-11 justify-center gap-0 px-0"
						: "w-full justify-start gap-3 px-3",
					isActive
						? "font-semibold text-sidebar-accent-foreground"
						: "text-muted-foreground hover:text-sidebar-foreground",
				)
			}
		>
			{({ isActive }) => (
				<>
					{isActive && !collapsed ? (
						<span
							aria-hidden="true"
							className="absolute top-1/2 -left-3 h-5 w-1 -translate-y-1/2 rounded-full bg-primary"
						/>
					) : null}
					<span className="grid size-5 shrink-0 place-items-center">
						<Icon name={item.icon} className="block size-full" />
					</span>
					<span
						className={cn(
							"min-w-0 truncate transition-[opacity,translate] duration-150 ease-out motion-reduce:transition-none",
							collapsed
								? "pointer-events-none w-0 overflow-hidden -translate-x-1 opacity-0"
								: "translate-x-0 opacity-100",
						)}
					>
						{label}
					</span>
				</>
			)}
		</NavLink>
	);

	if (!collapsed) {
		return link;
	}

	return (
		<Tooltip>
			<TooltipTrigger render={link} />
			<TooltipContent
				side="right"
				className="hidden border-border bg-popover text-popover-foreground shadow-lg lg:block"
			>
				{label}
			</TooltipContent>
		</Tooltip>
	);
}

function ShellSidebarFooter({
	collapsed,
	user,
}: {
	collapsed: boolean;
	user: AuthUserInfo | null;
}) {
	const displayName =
		user?.profile?.display_name?.trim() || user?.username?.trim() || "Player";

	if (!user) return null;

	return (
		<div className={cn("mt-auto", collapsed ? "px-2 py-3" : "px-4 pb-4")}>
			<Link
				to={accountPaths.settings}
				aria-label={displayName}
				className={cn(
					"flex items-center gap-3 rounded-xl bg-secondary/70 px-3 py-2.5 transition-colors hover:bg-secondary focus-visible:ring-3 focus-visible:ring-sidebar-ring/30 focus-visible:outline-none",
					collapsed && "justify-center px-0 py-2",
				)}
			>
				<UserAvatarImage
					name={displayName}
					avatar={user.profile?.avatar}
					size="sm"
					className="rounded-full bg-primary-soft text-primary ring-border/60"
				/>
				{!collapsed ? (
					<>
						<span className="min-w-0 flex-1">
							<span className="block truncate text-sm font-semibold text-sidebar-foreground">
								{displayName}
							</span>
							{user.email ? (
								<span className="block truncate text-xs text-muted-foreground">
									{user.email}
								</span>
							) : null}
						</span>
						<Icon
							name="CaretRight"
							className="size-3.5 shrink-0 text-muted-foreground"
						/>
					</>
				) : null}
			</Link>
		</div>
	);
}
