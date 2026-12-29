import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
	AuthFormCard,
	authEntryMainClassName,
	authPrimaryButtonClassName,
	authSecondaryButtonClassName,
} from "@/components/auth/AuthFormPrimitives";
import { LoginHero } from "@/components/auth/LoginHero";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { usePageTitle } from "@/hooks/usePageTitle";
import { useRecentSignIn } from "@/hooks/useRecentSignIn";
import {
	AUTH_REDIRECT_STATUS,
	appendAuthRedirectStatus,
} from "@/lib/authRedirectToast";
import { isExternalSignInGone } from "@/lib/externalSignIn";
import { Loading } from "@/router/Loading";
import {
	accountPaths,
	EXTERNAL_AUTH_PENDING_PARAM,
	loginPathWithReturn,
	publicPaths,
} from "@/router/routePaths";
import { externalAuthService } from "@/services/externalAuthService";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { ExternalAuthLinkDescription } from "@/types/api";

/** The page's state for a signed-in account: loading, the description, or "start again". */
type LinkView =
	| { kind: "loading" }
	| { kind: "ready"; description: ExternalAuthLinkDescription }
	| { kind: "startAgain" };

/** What the page is doing: nothing, linking, or declining. */
type Busy = "none" | "link" | "decline";

function readPending(search: string) {
	return (
		new URLSearchParams(search).get(EXTERNAL_AUTH_PENDING_PARAM)?.trim() ?? ""
	);
}

/**
 * The link page of an external sign-in whose address an account here
 * already has: nothing links by address, so the account's owner signs in
 * and links here, in the browser that started the sign-in. Signed out, the
 * page asks to sign in first and returns here; either way the sign-in can be
 * declined.
 */
export default function ExternalAuthLinkPage() {
	const { t } = useTranslation();
	const location = useLocation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const checking = useAuthStore((state) => state.checking);
	const bootstrap = useAuthStore((state) => state.bootstrap);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const pending = readPending(location.search);
	const [view, setView] = useState<LinkView>({ kind: "loading" });
	const [busy, setBusy] = useState<Busy>("none");
	const { withRecentSignIn, reverifyDialog } = useRecentSignIn();
	const brandTitle = branding.title || t("brand.name");
	const here = `${location.pathname}${location.search}`;

	usePageTitle(t("login.externalAuthLinkTitle"));

	useEffect(() => {
		if (checking) void bootstrap();
	}, [bootstrap, checking]);

	useEffect(() => {
		if (!isAuthenticated || pending.length === 0) return;
		const controller = new AbortController();
		setView({ kind: "loading" });
		externalAuthService
			.describeLink(pending, controller.signal)
			.then((description) => setView({ kind: "ready", description }))
			.catch((error: unknown) => {
				if (controller.signal.aborted) return;
				if (!isExternalSignInGone(error)) handleApiError(error);
				setView({ kind: "startAgain" });
			});
		return () => controller.abort();
	}, [isAuthenticated, pending]);

	if (checking) return <Loading surface="public" />;

	async function link() {
		setBusy("link");
		try {
			const outcome = await withRecentSignIn(() =>
				externalAuthService.completeLink(pending),
			);
			if (outcome.status === "cancelled") return;
			if (outcome.value.status === "already_linked") {
				toast.info(t("login.externalAuthLinkAlreadyLinked"));
			}
			navigate(
				appendAuthRedirectStatus(
					accountPaths.settings,
					AUTH_REDIRECT_STATUS.externalAuthLinked,
				),
				{ replace: true },
			);
		} catch (error) {
			if (isExternalSignInGone(error)) {
				setView({ kind: "startAgain" });
				return;
			}
			handleApiError(error);
		} finally {
			setBusy("none");
		}
	}

	async function decline() {
		setBusy("decline");
		try {
			await externalAuthService.declineLink(pending);
			toast.success(t("login.externalAuthLinkDeclined"));
			navigate(isAuthenticated ? accountPaths.home : publicPaths.login, {
				replace: true,
			});
		} catch (error) {
			handleApiError(error);
		} finally {
			setBusy("none");
		}
	}

	const startAgain =
		pending.length === 0 || (isAuthenticated && view.kind === "startAgain");
	const description = view.kind === "ready" ? view.description : null;
	const title = startAgain
		? t("login.externalAuthStartAgainTitle")
		: t("login.externalAuthLinkTitle");
	const text = startAgain
		? t("login.externalAuthStartAgainDescription")
		: !isAuthenticated
			? t("login.externalAuthLinkSignedOutDescription")
			: description
				? t("login.externalAuthLinkDescription", {
						account: description.external_account,
						provider: description.provider_display_name,
					})
				: "";
	const heroHeadline = startAgain
		? {
				greeting: t("login.externalAuthStartAgainHeroGreeting"),
				titleMain: t("login.externalAuthStartAgainHeroTitleMain"),
				titleAccent: t("login.externalAuthStartAgainHeroTitleAccent"),
			}
		: !isAuthenticated
			? {
					greeting: t("login.externalAuthLinkSignedOutHeroGreeting"),
					titleMain: t("login.externalAuthLinkSignedOutHeroTitleMain"),
					titleAccent: t("login.externalAuthLinkSignedOutHeroTitleAccent"),
				}
			: {
					greeting: t("login.externalAuthLinkHeroGreeting"),
					titleMain: t("login.externalAuthLinkHeroTitleMain"),
					titleAccent: t("login.externalAuthLinkHeroTitleAccent"),
				};
	const heroDescription = startAgain
		? t("login.externalAuthStartAgainHeroDescription")
		: !isAuthenticated
			? t("login.externalAuthLinkSignedOutHeroDescription")
			: description
				? t("login.externalAuthLinkHeroDescription")
				: t("login.externalAuthLinkLoading");

	return (
		<PublicEntryShell branding={branding} title={brandTitle} variant="auth">
			{reverifyDialog}
			<main className={authEntryMainClassName}>
				<LoginHero headline={heroHeadline} description={heroDescription} />
				<AuthFormCard title={title} description={text}>
					{description && !startAgain ? (
						<div className="mt-5 grid gap-1 rounded-xl bg-secondary/45 px-4 py-3 text-sm leading-6 text-muted-foreground">
							{description.address.kind !== "none" ? (
								<p>
									{t("login.externalAuthLinkEmail", {
										email: description.address.email,
									})}
								</p>
							) : null}
							{description.address.kind === "another_account" ? (
								<p>{t("login.externalAuthLinkAddressHasAnotherAccount")}</p>
							) : null}
						</div>
					) : null}
					<div className="mt-7 grid gap-3">
						{startAgain ? null : !isAuthenticated ? (
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								onClick={() => navigate(loginPathWithReturn(here))}
							>
								<Icon name="SignIn" className="size-4" />
								{t("login.externalAuthLinkSignIn")}
							</Button>
						) : description ? (
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								disabled={busy !== "none"}
								onClick={() => void link()}
							>
								<Icon
									name={busy === "link" ? "Spinner" : "Link"}
									className={busy === "link" ? "size-4 animate-spin" : "size-4"}
								/>
								{t("login.externalAuthLinkSubmit")}
							</Button>
						) : (
							<Icon
								name="Spinner"
								className="mx-auto size-5 animate-spin text-muted-foreground"
							/>
						)}
						{startAgain ? (
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								onClick={() => navigate(publicPaths.login)}
							>
								<Icon name="SignIn" className="size-4" />
								{t("login.backToLogin")}
							</Button>
						) : (
							<Button
								type="button"
								variant="outline"
								className={authSecondaryButtonClassName}
								disabled={busy !== "none"}
								onClick={() => void decline()}
							>
								<Icon
									name={busy === "decline" ? "Spinner" : "X"}
									className={
										busy === "decline" ? "size-4 animate-spin" : "size-4"
									}
								/>
								{t("login.externalAuthLinkDecline")}
							</Button>
						)}
					</div>
				</AuthFormCard>
			</main>
			<PublicFooter showBanner={false} />
		</PublicEntryShell>
	);
}
