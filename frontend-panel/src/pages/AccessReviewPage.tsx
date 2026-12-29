import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useNavigate } from "react-router-dom";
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
import { Loading } from "@/router/Loading";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/** What the page is doing: nothing, finishing the review, or signing out. */
type Pending = "none" | "finish" | "signOut";

/**
 * The access review a password reset opens: the session takes nothing else
 * until it is finished. Finishing signs out every other session of the
 * account (launchers included) and cancels pending second-step sign-ins;
 * this browser goes on with a full session.
 */
export default function AccessReviewPage() {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const checking = useAuthStore((state) => state.checking);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const accessReviewRequired = useAuthStore(
		(state) => state.accessReviewRequired,
	);
	const finishAccessReview = useAuthStore((state) => state.finishAccessReview);
	const clear = useAuthStore((state) => state.clear);
	const logout = useAuthStore((state) => state.logout);
	const [pending, setPending] = useState<Pending>("none");
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(t("login.accessReviewTitle"));

	if (checking) return <Loading surface="public" />;
	if (!isAuthenticated) return <Navigate to={publicPaths.login} replace />;
	if (!accessReviewRequired) {
		return <Navigate to={accountPaths.home} replace />;
	}

	async function finish() {
		setPending("finish");
		try {
			await finishAccessReview();
			toast.success(t("login.accessReviewSuccess"));
			navigate(accountPaths.home, { replace: true });
		} catch (error) {
			if (error instanceof ApiError && error.code === "auth.sign_in_again") {
				clear();
				navigate(publicPaths.login, { replace: true });
				return;
			}
			handleApiError(error);
		} finally {
			setPending("none");
		}
	}

	async function signOut() {
		setPending("signOut");
		try {
			await logout();
			navigate(publicPaths.login, { replace: true });
		} catch (error) {
			handleApiError(error);
		} finally {
			setPending("none");
		}
	}

	return (
		<PublicEntryShell branding={branding} title={brandTitle} variant="auth">
			<main className={authEntryMainClassName}>
				<LoginHero
					headline={{
						greeting: t("login.accessReviewHeroGreeting"),
						titleMain: t("login.accessReviewHeroTitleMain"),
						titleAccent: t("login.accessReviewHeroTitleAccent"),
					}}
					description={t("login.accessReviewHeroDescription")}
				/>
				<AuthFormCard
					title={t("login.accessReviewTitle")}
					description={t("login.accessReviewDescription")}
				>
					<ul className="mt-2 list-disc space-y-2 pl-5 text-muted-foreground text-sm">
						<li>{t("login.accessReviewSignsOutOthers")}</li>
						<li>{t("login.accessReviewCancelsPending")}</li>
						<li>{t("login.accessReviewKeepsThisSession")}</li>
					</ul>
					<div className="pt-5">
						<Button
							type="button"
							className={`w-full ${authPrimaryButtonClassName}`}
							disabled={pending !== "none"}
							onClick={() => void finish()}
						>
							<Icon
								name={pending === "finish" ? "Spinner" : "Shield"}
								className={
									pending === "finish" ? "size-4 animate-spin" : "size-4"
								}
							/>
							{t("login.accessReviewSubmit")}
						</Button>
					</div>
					<div className="mt-5 border-border/70 border-t pt-4">
						<Button
							type="button"
							variant="outline"
							className={`w-full ${authSecondaryButtonClassName}`}
							disabled={pending !== "none"}
							onClick={() => void signOut()}
						>
							<Icon
								name={pending === "signOut" ? "Spinner" : "SignOut"}
								className={
									pending === "signOut" ? "size-4 animate-spin" : "size-4"
								}
							/>
							{t("nav.logout")}
						</Button>
					</div>
				</AuthFormCard>
			</main>

			<PublicFooter showBanner={false} />
		</PublicEntryShell>
	);
}
