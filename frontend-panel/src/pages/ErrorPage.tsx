import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
	isRouteErrorResponse,
	Link,
	useNavigate,
	useRouteError,
} from "react-router-dom";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { buttonVariants } from "@/components/ui/buttonVariants";
import type { IconName } from "@/components/ui/icon";
import { Icon, REFRESH_ICON_NAME } from "@/components/ui/icon";
import { usePageTitle } from "@/hooks/usePageTitle";
import { goToLandingPage } from "@/lib/landing";
import { cn } from "@/lib/utils";
import { publicPaths } from "@/router/routePaths";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

type RouteErrorState = {
	code: string;
	detail: string;
	isNotFound: boolean;
	status: number | null;
};

const reasonItems = [
	{ id: "address", icon: "Link", label: "errorPage.reasonAddress" },
	{ id: "moved", icon: REFRESH_ICON_NAME, label: "errorPage.reasonMoved" },
	{ id: "permission", icon: "Lock", label: "errorPage.reasonPermission" },
] as const satisfies readonly {
	id: string;
	icon: IconName;
	label: string;
}[];

function readRouteError(error: unknown): RouteErrorState {
	if (isRouteErrorResponse(error)) {
		const isNotFound = error.status === 404;
		return {
			code: isNotFound
				? "ERR_404_NOT_FOUND"
				: `ERR_ROUTE_${error.status || "UNKNOWN"}`,
			detail: `${error.status} ${error.statusText}`.trim(),
			isNotFound,
			status: error.status,
		};
	}

	if (error instanceof Error) {
		return {
			code: "ERR_ROUTE_LOAD_FAILED",
			detail: error.message,
			isNotFound: false,
			status: null,
		};
	}

	return {
		code: "ERR_ROUTE_LOAD_FAILED",
		detail: "Route failed",
		isNotFound: false,
		status: null,
	};
}

export default function ErrorPage() {
	const error = useRouteError();
	const navigate = useNavigate();
	const { t } = useTranslation();
	const [detailsOpen, setDetailsOpen] = useState(false);
	const branding = useFrontendConfigStore((state) => state.branding);
	const errorState = readRouteError(error);
	const serverName = branding.title || t("home.titleFallback");
	const pageTitle = errorState.isNotFound
		? t("errorPage.notFoundTitle")
		: t("errorPage.genericTitle");

	usePageTitle(pageTitle);

	function goBack() {
		if (window.history.length > 1) {
			navigate(-1);
			return;
		}
		goToLandingPage(publicPaths.home);
	}

	return (
		<PublicEntryShell
			branding={branding}
			title={serverName}
			variant="home"
			hideLanguageOnMobile
			footer={<PublicFooter showBanner={false} />}
		>
			<main className="mx-auto grid w-full max-w-[92rem] flex-1 items-center gap-10 px-4 pt-6 pb-14 sm:px-8 lg:grid-cols-[minmax(0,1.1fr)_minmax(22rem,28rem)] lg:px-12">
				<section className="public-home-enter min-w-0 py-6">
					<div className="inline-flex items-center gap-2 rounded-full bg-primary-soft px-3 py-1.5 text-sm font-medium text-primary">
						<Icon name="CircleAlert" className="size-4" />
						<span>{errorState.status === 404 ? "404" : "ERR"}</span>
					</div>
					<h1 className="mt-5 max-w-2xl text-balance text-4xl font-semibold leading-tight tracking-normal text-foreground sm:text-5xl">
						{pageTitle}
					</h1>
					<p className="mt-4 max-w-xl text-base leading-7 text-muted-foreground">
						{errorState.isNotFound
							? t("errorPage.notFoundDescription")
							: t("errorPage.genericDescription")}
					</p>

					<div className="mt-8 flex flex-wrap gap-3">
						<Link
							reloadDocument
							to={publicPaths.home}
							className={cn(
								buttonVariants({ size: "lg" }),
								"h-11 rounded-full px-5",
							)}
						>
							<Icon name="ArrowLeft" className="size-4" />
							{t("errorPage.backHome")}
						</Link>
						<button
							type="button"
							className={cn(
								buttonVariants({ variant: "outline", size: "lg" }),
								"h-11 rounded-full border-border/70 bg-card/70 px-5",
							)}
							onClick={goBack}
						>
							<Icon name="Undo" className="size-4" />
							{t("errorPage.backPrevious")}
						</button>
					</div>

					<div className="mt-8 flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
						<span>{t("errorPage.errorCode")}</span>
						<code className="rounded-lg bg-secondary/60 px-2.5 py-1 font-mono text-xs text-foreground/80">
							{errorState.code}
						</code>
					</div>
				</section>

				<aside
					className="public-home-enter grid min-w-0 gap-3"
					style={{ animationDelay: "120ms" }}
					aria-label={t("errorPage.supportPanel")}
				>
					<div className="rounded-2xl bg-card p-6">
						<h2 className="text-base font-semibold text-foreground">
							{t("errorPage.reasonTitle")}
						</h2>
						<ul className="mt-4 grid gap-3 text-sm text-muted-foreground">
							{reasonItems.map((item) => (
								<li key={item.id} className="flex items-center gap-3">
									<span className="grid size-8 shrink-0 place-items-center rounded-xl bg-primary-soft text-primary">
										<Icon name={item.icon} className="size-4" />
									</span>
									<span>{t(item.label)}</span>
								</li>
							))}
						</ul>
					</div>

					<div className="rounded-2xl bg-card p-6">
						<h2 className="text-base font-semibold text-foreground">
							{t("errorPage.helpTitle")}
						</h2>
						<p className="mt-2 text-sm leading-6 text-muted-foreground">
							{t("errorPage.helpDescription")}
						</p>
						<div className="mt-4 overflow-hidden rounded-xl bg-secondary/45">
							<button
								type="button"
								className="flex w-full items-center justify-between gap-3 px-4 py-3 text-sm font-medium text-foreground outline-none transition-colors hover:bg-secondary/60 focus-visible:ring-3 focus-visible:ring-ring/30"
								aria-expanded={detailsOpen}
								aria-controls="route-error-detail"
								onClick={() => setDetailsOpen((open) => !open)}
							>
								<span className="flex min-w-0 items-center gap-2">
									<Icon
										name="CircleAlert"
										className="size-4 shrink-0 text-primary"
									/>
									<span>
										{detailsOpen
											? t("errorPage.detailCollapse")
											: t("errorPage.detailExpand")}
									</span>
								</span>
								<Icon
									name="CaretDown"
									className={cn(
										"size-4 shrink-0 text-muted-foreground transition-transform duration-200 motion-reduce:transition-none",
										detailsOpen && "rotate-180",
									)}
								/>
							</button>
							<div
								id="route-error-detail"
								className={cn(
									"grid transition-[grid-template-rows,opacity] duration-200 ease-out motion-reduce:transition-none",
									detailsOpen
										? "grid-rows-[1fr] opacity-100"
										: "grid-rows-[0fr] opacity-0",
								)}
							>
								<div className="min-h-0 overflow-hidden">
									<pre className="mx-4 mb-4 max-h-32 overflow-auto rounded-lg bg-card p-3 font-mono text-[0.72rem] leading-5 text-muted-foreground">
										{errorState.detail}
									</pre>
								</div>
							</div>
						</div>
					</div>
				</aside>
			</main>
		</PublicEntryShell>
	);
}
