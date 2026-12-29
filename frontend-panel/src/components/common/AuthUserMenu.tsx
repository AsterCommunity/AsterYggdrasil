import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { UserAvatarImage } from "@/components/common/UserAvatarImage";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Icon } from "@/components/ui/icon";
import { persistLanguagePreference } from "@/i18n";
import { firstAdminPathForScopes } from "@/lib/operatorScopes";
import { cn } from "@/lib/utils";
import { accountPaths, adminPaths, publicPaths } from "@/router/routePaths";
import { THEME_MODES, useThemeStore } from "@/stores/themeStore";
import type { AuthUserInfo } from "@/types/api";

const THEME_OPTIONS = [
	{ mode: THEME_MODES.light, icon: "Sun", labelKey: "shell.theme.light" },
	{ mode: THEME_MODES.dark, icon: "Moon", labelKey: "shell.theme.dark" },
	{
		mode: THEME_MODES.system,
		icon: "Monitor",
		labelKey: "shell.theme.system",
	},
] as const;

const LANGUAGE_OPTIONS = [
	{ value: "en-US", labelKey: "shell.preferences.en" },
	{ value: "zh-CN", labelKey: "shell.preferences.zh" },
] as const;

type AuthUserMenuProps = {
	user: AuthUserInfo;
	scope?: "public" | "account" | "admin";
	onLogout: () => void;
	className?: string;
	showAccountLink?: boolean;
};

export function AuthUserMenu({
	user,
	scope = "account",
	onLogout,
	className,
	showAccountLink = true,
}: AuthUserMenuProps) {
	const { t, i18n } = useTranslation();
	const themeMode = useThemeStore((state) => state.mode);
	const setThemeMode = useThemeStore((state) => state.setMode);
	const currentLanguage = i18n.language?.startsWith("zh") ? "zh-CN" : "en-US";
	const userName = user.username.trim() || "User";
	const displayName = user.profile?.display_name?.trim() || userName;
	const avatar = user.profile?.avatar;
	const isAdmin = user.role === "admin";
	const firstOperatorAdminPath =
		user.role === "operator"
			? firstAdminPathForScopes(user.operator_scopes ?? [])
			: null;
	const adminEntryPath = isAdmin ? adminPaths.overview : firstOperatorAdminPath;
	const isAppScope = scope !== "public";

	return (
		<DropdownMenu>
			<DropdownMenuTrigger
				render={
					<Button
						type="button"
						variant="ghost"
						size="sm"
						className={cn(
							"h-10 min-w-0 max-w-60 gap-2 rounded-full px-1.5 hover:bg-secondary/60 aria-expanded:bg-secondary/60 sm:px-2",
							className,
						)}
						aria-label={displayName}
					/>
				}
			>
				<UserAvatarImage
					name={displayName}
					avatar={avatar}
					size="sm"
					className="rounded-full bg-muted/80 text-muted-foreground ring-border/60"
				/>
				<span className="hidden min-w-0 max-w-28 truncate text-sm font-semibold sm:block">
					{displayName}
				</span>
				{isAdmin || firstOperatorAdminPath ? (
					<Badge
						variant="outline"
						className="hidden border-border/50 bg-background/70 px-1.5 py-0 text-[11px] text-muted-foreground md:inline-flex"
					>
						{isAdmin ? "admin" : "operator"}
					</Badge>
				) : null}
				<Icon
					name="CaretDown"
					className="hidden size-3.5 shrink-0 text-muted-foreground sm:block"
				/>
			</DropdownMenuTrigger>
			<DropdownMenuContent
				align="end"
				className="w-64 border-border/70 bg-popover/95 p-2 text-popover-foreground shadow-2xl backdrop-blur-xl"
			>
				<div className="flex items-center gap-3 rounded-md bg-muted/35 px-3 py-2">
					<UserAvatarImage
						name={displayName}
						avatar={avatar}
						size="md"
						className="rounded-full bg-muted/70 text-muted-foreground ring-border/60"
					/>
					<div className="min-w-0">
						<div className="truncate text-sm font-semibold text-popover-foreground">
							{displayName}
						</div>
						<div className="mt-0.5 text-xs text-muted-foreground">
							<span className="truncate">
								@{userName}
								{user.role ? ` · ${user.role}` : ""}
							</span>
						</div>
					</div>
				</div>
				{scope === "public" ? (
					<div
						className={cn(
							"mt-2 grid gap-1",
							!showAccountLink && !adminEntryPath && "hidden",
						)}
					>
						{showAccountLink ? (
							<DropdownMenuItem
								render={<Link to={accountPaths.home} />}
								className="flex min-h-9 items-center gap-2 rounded-md px-3 py-2 text-sm text-popover-foreground transition-colors hover:bg-accent focus:bg-accent"
							>
								<Icon name="Gauge" className="size-4 text-muted-foreground" />
								{t("nav.account")}
							</DropdownMenuItem>
						) : null}
						{adminEntryPath ? (
							<DropdownMenuItem
								render={<Link to={adminEntryPath} />}
								className="flex min-h-9 items-center gap-2 rounded-md px-3 py-2 text-sm text-popover-foreground transition-colors hover:bg-accent focus:bg-accent"
							>
								<Icon name="Shield" className="size-4 text-muted-foreground" />
								{t("nav.admin")}
							</DropdownMenuItem>
						) : null}
					</div>
				) : isAppScope ? (
					<div className="mt-2 grid gap-1">
						<DropdownMenuItem
							render={<Link to={accountPaths.settings} />}
							className="flex min-h-9 items-center gap-2 rounded-md px-3 py-2 text-sm text-popover-foreground transition-colors hover:bg-accent focus:bg-accent"
						>
							<Icon name="Gear" className="size-4 text-muted-foreground" />
							{t("nav.personalSettings")}
						</DropdownMenuItem>
						{scope === "account" && adminEntryPath ? (
							<DropdownMenuItem
								render={<Link to={adminEntryPath} />}
								className="flex min-h-9 items-center gap-2 rounded-md px-3 py-2 text-sm text-popover-foreground transition-colors hover:bg-accent focus:bg-accent"
							>
								<Icon name="Shield" className="size-4 text-muted-foreground" />
								{t("nav.admin")}
							</DropdownMenuItem>
						) : null}
						<DropdownMenuItem
							render={<Link reloadDocument to={publicPaths.home} />}
							className="flex min-h-9 items-center gap-2 rounded-md px-3 py-2 text-sm text-popover-foreground transition-colors hover:bg-accent focus:bg-accent"
						>
							<Icon name="House" className="size-4 text-muted-foreground" />
							{t("common.backToHome")}
						</DropdownMenuItem>
					</div>
				) : null}
				<div className="mx-2 my-1 h-px bg-border/60" />
				<div className="px-1 py-0.5">
					<div className="flex items-center justify-between gap-3 px-2 py-1.5">
						<span className="text-[11px] font-medium tracking-[0.16em] text-muted-foreground uppercase">
							{t("shell.preferences.theme")}
						</span>
						<div className="flex items-center gap-1 rounded-lg bg-secondary/70 p-1">
							{THEME_OPTIONS.map((option) => (
								<Button
									key={option.mode}
									type="button"
									variant={themeMode === option.mode ? "secondary" : "ghost"}
									size="icon-xs"
									className="rounded-md"
									aria-label={t(option.labelKey)}
									aria-pressed={themeMode === option.mode}
									onClick={() => setThemeMode(option.mode)}
								>
									<Icon name={option.icon} />
								</Button>
							))}
						</div>
					</div>
					<div className="mx-2 my-0.5 h-px bg-border/60" />
					<div className="flex items-center justify-between gap-3 px-2 py-1.5">
						<span className="text-[11px] font-medium tracking-[0.16em] text-muted-foreground uppercase">
							{t("shell.preferences.language")}
						</span>
						<div className="flex items-center gap-1 rounded-lg bg-secondary/70 p-1">
							{LANGUAGE_OPTIONS.map((option) => (
								<Button
									key={option.value}
									type="button"
									variant={
										currentLanguage === option.value ? "secondary" : "ghost"
									}
									size="xs"
									className="min-w-9 rounded-md"
									aria-pressed={currentLanguage === option.value}
									onClick={() => {
										if (currentLanguage === option.value) return;
										persistLanguagePreference(option.value);
										void i18n.changeLanguage(option.value);
									}}
								>
									{t(option.labelKey)}
								</Button>
							))}
						</div>
					</div>
				</div>
				<div className="mx-2 my-1 h-px bg-border/60" />
				<DropdownMenuItem
					render={<button type="button" />}
					variant="destructive"
					className="mt-2 flex min-h-9 w-full items-center justify-start gap-2 rounded-md px-3 py-2 text-left text-sm transition-colors hover:bg-destructive/10 focus:bg-destructive/10"
					onClick={onLogout}
				>
					<Icon name="SignOut" className="size-4" />
					{t("nav.logout")}
				</DropdownMenuItem>
			</DropdownMenuContent>
		</DropdownMenu>
	);
}
