import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { LanguageMenu } from "@/components/common/LanguageMenu";
import { BrandMark } from "@/components/layout/BrandMark";
import { ThemeToggleButton } from "@/components/layout/ThemeToggleButton";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import type { AppliedBranding } from "@/lib/branding";
import { cn } from "@/lib/utils";

type PublicEntryShellProps = {
	branding: AppliedBranding;
	title: string;
	variant: "home" | "auth";
	children: ReactNode;
	headerNav?: ReactNode;
	headerActions?: ReactNode;
	footer?: ReactNode;
	hideLanguageOnMobile?: boolean;
	hidePreferenceControls?: boolean;
};

export function PublicEntryShell({
	branding,
	title,
	variant,
	children,
	headerNav,
	headerActions,
	footer,
	hideLanguageOnMobile = false,
	hidePreferenceControls = false,
}: PublicEntryShellProps) {
	const { t } = useTranslation();

	return (
		<div
			data-theme-surface="public-shell"
			data-public-variant={variant}
			className="app-shell relative min-h-dvh min-w-0 overflow-x-clip bg-background text-foreground"
		>
			{variant === "auth" ? (
				<div
					aria-hidden="true"
					className="pointer-events-none fixed inset-0 z-0 overflow-hidden"
				>
					<img
						data-slot="public-auth-backdrop-image"
						src={`${import.meta.env.BASE_URL}static/images/login-bg.webp`}
						alt=""
						className="size-full object-cover object-center dark:brightness-[.68] dark:saturate-[.9]"
					/>
					<div className="absolute inset-0 bg-gradient-to-r from-background/80 via-background/25 to-background/5 dark:from-background/92 dark:via-background/70 dark:to-background/35" />
				</div>
			) : null}
			<div className="relative z-10 flex min-h-dvh flex-col">
				{variant === "home" ? (
					// 顶栏悬浮在 Hero 图上：用一层极淡的顶部渐变托底，保证导航和用户名可读
					<div
						aria-hidden="true"
						data-slot="public-header-scrim"
						className="pointer-events-none absolute inset-x-0 top-0 z-10 h-24 bg-gradient-to-b from-background/90 via-background/50 to-transparent"
					/>
				) : null}
				<header
					data-theme-surface="chrome"
					className="relative z-20 mx-auto flex h-20 w-full min-w-0 max-w-[92rem] items-center justify-between gap-4 px-4 sm:px-8 lg:px-12"
				>
					<Link
						reloadDocument
						to="/"
						className="flex min-w-0 flex-1 items-center gap-3"
					>
						<BrandMark
							branding={branding}
							className="size-10 shrink-0 object-contain"
							wordmarkClassName="h-10 max-w-52"
						/>
						<span className="min-w-0">
							<span className="block truncate text-xl font-semibold tracking-normal text-foreground">
								{title}
							</span>
						</span>
					</Link>
					{headerNav ? (
						<nav className="hidden min-w-0 flex-1 items-center justify-center gap-6 text-sm font-medium whitespace-nowrap text-foreground/75 md:flex">
							{headerNav}
						</nav>
					) : null}
					<nav className="ml-auto flex shrink-0 items-center gap-2">
						{hidePreferenceControls ? null : (
							<>
								<ThemeToggleButton />
								<LanguageMenu compactOnMobile={hideLanguageOnMobile} />
							</>
						)}
						{headerActions ??
							(variant === "auth" ? (
								<Link
									reloadDocument
									to="/"
									className={cn(
										buttonVariants({ variant: "outline", size: "sm" }),
										"h-10 rounded-full border-border/70 bg-card/75 px-4 backdrop-blur",
									)}
								>
									<Icon name="House" className="size-4" />
									{t("common.backToHome")}
								</Link>
							) : null)}
					</nav>
				</header>
				{children}
			</div>
			{footer ? (
				<div data-theme-surface="public-shell" className="relative z-10">
					{footer}
				</div>
			) : null}
		</div>
	);
}
