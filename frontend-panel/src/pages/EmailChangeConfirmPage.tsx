import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
	AuthFormCard,
	authPrimaryButtonClassName,
	authSecondaryButtonClassName,
} from "@/components/auth/AuthFormPrimitives";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { usePageTitle } from "@/hooks/usePageTitle";
import { readLinkToken } from "@/lib/linkToken";
import { accountPaths } from "@/router/routePaths";
import { authService } from "@/services/authService";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/** What the page shows: the confirm button, or why the change did not happen. */
type ConfirmState = "ready" | "link-not-valid" | "choose-another";

/**
 * The page an email-change mail links to. The change is confirmed in a
 * signed-in session of the account (the route sits behind the sign-in gate),
 * by an explicit click, so opening the link alone changes nothing.
 */
export default function EmailChangeConfirmPage() {
	const { t } = useTranslation();
	const { hash } = useLocation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const refreshUser = useAuthStore((state) => state.refreshUser);
	const token = readLinkToken(hash);
	const [state, setState] = useState<ConfirmState>(
		token.length > 0 ? "ready" : "link-not-valid",
	);
	const [submitting, setSubmitting] = useState(false);
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(t("personalSettings.emailChangeConfirmTitle"));

	async function confirm() {
		setSubmitting(true);
		try {
			const answer = await authService.confirmEmailChange(token);
			if (answer === "choose_another") {
				setState("choose-another");
				return;
			}
			await refreshUser();
			toast.success(
				t(
					answer === "proven"
						? "personalSettings.emailChangeProven"
						: "personalSettings.emailChangeConfirmed",
				),
			);
			navigate(accountPaths.settings, { replace: true });
		} catch (error) {
			if (error instanceof ApiError && error.code === "auth.link_not_valid") {
				setState("link-not-valid");
				return;
			}
			toast.error(getApiErrorMessage(error));
		} finally {
			setSubmitting(false);
		}
	}

	const description =
		state === "link-not-valid"
			? t("personalSettings.emailChangeLinkNotValid")
			: state === "choose-another"
				? t("personalSettings.emailChangeChooseAnother")
				: t("personalSettings.emailChangeConfirmDescription");

	return (
		<PublicEntryShell
			branding={branding}
			title={brandTitle}
			tagline={t("brand.tagline")}
			variant="auth"
		>
			<main className="app-route-transition mx-auto flex w-full max-w-[36rem] flex-1 items-center px-4 py-8 sm:px-8">
				<AuthFormCard
					title={t("personalSettings.emailChangeConfirmTitle")}
					description={description}
				>
					<div className="mt-7 grid gap-3">
						{state === "ready" ? (
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								disabled={submitting}
								onClick={() => void confirm()}
							>
								<Icon
									name={submitting ? "Spinner" : "EnvelopeSimple"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{t("personalSettings.emailChangeConfirmSubmit")}
							</Button>
						) : null}
						<Button
							type="button"
							variant="outline"
							className={authSecondaryButtonClassName}
							onClick={() => navigate(accountPaths.settings)}
						>
							<Icon name="User" className="size-4" />
							{t("personalSettings.emailChangeBackToSettings")}
						</Button>
					</div>
				</AuthFormCard>
			</main>
		</PublicEntryShell>
	);
}
