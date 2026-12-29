import type { ReactNode } from "react";
import { Link } from "react-router-dom";
import { LanguageMenu } from "@/components/common/LanguageMenu";
import { BrandMark } from "@/components/layout/BrandMark";
import { ThemeToggleButton } from "@/components/layout/ThemeToggleButton";
import type { AppliedBranding } from "@/lib/branding";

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
	return (
		<div
			data-theme-surface="public-shell"
			data-public-variant={variant}
			className="app-shell relative min-h-dvh min-w-0 overflow-x-clip bg-background text-foreground"
		>
			<div className="relative z-10 flex min-h-dvh flex-col">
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
						<nav className="hidden min-w-0 flex-1 items-center justify-center gap-6 text-sm font-medium text-muted-foreground md:flex">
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
						{headerActions}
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
