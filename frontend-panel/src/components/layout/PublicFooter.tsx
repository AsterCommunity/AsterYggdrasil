import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { BrandMark } from "@/components/layout/BrandMark";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/**
 * Shared footer for landing, texture library and auth pages. The bottom row
 * keeps the deployment's own branding and site links instead of hardcoding
 * AsterCommunity, so self-hosted instances stay neutral; `showBanner` adds the
 * "Your world is waiting" call-to-action used on the landing page.
 */
export function PublicFooter({ showBanner = true }: { showBanner?: boolean }) {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const year = new Date().getFullYear();
	const title = branding.title || t("brand.name");
	const description = branding.description || t("footer.description");
	const footerLinks = [
		{ id: "account", to: accountPaths.home, label: "nav.account" },
		{
			id: "texture-library",
			to: publicPaths.textureLibrary,
			label: "nav.textureLibrary",
			reloadDocument: true,
		},
		{ id: "tos", to: publicPaths.tos, label: "nav.tos" },
		{ id: "privacy", to: publicPaths.privacy, label: "nav.privacy" },
	].filter((link) => link.id !== "texture-library" || textureLibraryEnabled);

	return (
		<footer className="mx-auto w-full max-w-[92rem] px-4 pb-8 sm:px-8 lg:px-12">
			<div
				className={cn(
					!showBanner &&
						"rounded-2xl bg-card/80 px-5 pt-5 pb-4 backdrop-blur-md sm:px-6",
				)}
			>
				{showBanner ? (
					<div className="grid items-center gap-6 rounded-[2rem] bg-primary-soft/80 px-6 py-8 sm:px-10 lg:grid-cols-[minmax(0,1fr)_auto]">
						<div className="min-w-0">
							<h2 className="text-xl font-semibold tracking-normal text-foreground sm:text-2xl">
								{t("home.footerTitle")}
							</h2>
							<p className="mt-1 text-sm text-muted-foreground">
								{t("home.footerDescription")}
							</p>
						</div>
						<Link
							to={isAuthenticated ? accountPaths.home : publicPaths.login}
							className={cn(
								buttonVariants({ size: "lg" }),
								"h-11 justify-center rounded-full px-5",
							)}
						>
							{t("home.footerAction")}
							<Icon name="ArrowRight" className="size-4" />
						</Link>
					</div>
				) : null}

				<div
					className={cn(
						"mt-8 grid gap-6 border-b border-border/70 pb-6 md:grid-cols-[minmax(0,1fr)_auto] md:items-center",
						!showBanner && "mt-0",
					)}
				>
					<div className="flex min-w-0 items-center gap-3">
						<BrandMark branding={branding} className="size-9 shrink-0" />
						<div className="min-w-0">
							<div className="truncate text-sm font-semibold text-foreground">
								{title}
							</div>
							<p className="mt-1 max-w-md text-xs leading-5 text-muted-foreground">
								{description}
							</p>
						</div>
					</div>
					<nav
						aria-label={t("footer.navigation")}
						className="flex flex-wrap items-center gap-x-6 gap-y-2 text-sm text-muted-foreground"
					>
						{footerLinks.map((link) => (
							<Link
								key={link.id}
								to={link.to}
								reloadDocument={"reloadDocument" in link}
								className="transition-colors hover:text-foreground"
							>
								{t(link.label)}
							</Link>
						))}
					</nav>
				</div>

				<div className="mt-5 text-xs text-muted-foreground">
					{t("footer.copyright", { year, name: title })}
				</div>
			</div>
		</footer>
	);
}
