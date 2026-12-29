import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
	AuthFormCard,
	AuthIconTextField,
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
import { isExternalSignInGone } from "@/lib/externalSignIn";
import { emailSchema } from "@/lib/validation";
import { leaveForReturnTarget } from "@/router/returnTarget";
import {
	accountPaths,
	EXTERNAL_AUTH_PENDING_PARAM,
	externalAuthLinkPath,
	publicPaths,
} from "@/router/routePaths";
import { externalAuthService } from "@/services/externalAuthService";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/**
 * What the page shows: the address form, "check your mail", the mailed
 * link's confirm button, "open it where you started", or "start again".
 */
type MailStepView = "address" | "sent" | "confirm" | "paste" | "startAgain";

/**
 * The pending sign-in and the mailed link's secret. The callback sends the
 * browser here with `?pending=`; the mailed link carries both in its fragment
 * (`#token=…&pending=…`, Forge's link URL), which never reaches a server.
 */
function readMailStepParams(search: string, hash: string) {
	const query = new URLSearchParams(search);
	const fragment = new URLSearchParams(hash.replace(/^#/, ""));
	const read = (params: URLSearchParams, name: string) =>
		params.get(name)?.trim() ?? "";
	return {
		pending:
			read(fragment, EXTERNAL_AUTH_PENDING_PARAM) ||
			read(query, EXTERNAL_AUTH_PENDING_PARAM),
		token: read(fragment, "token"),
	};
}

/**
 * The mail step of an external sign-in. The callback sends the browser here
 * when the provider gave no address this site may use: the visitor names
 * one and gets a link. The mailed link opens this page again with its token
 * in the fragment;
 * confirming it, in the browser that started the sign-in, signs in (or, when
 * an account already has the address, sends its owner to sign in and link).
 */
export default function ExternalAuthConfirmEmailPage() {
	const { t } = useTranslation();
	const { search, hash } = useLocation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const confirmExternalMailStep = useAuthStore(
		(state) => state.confirmExternalMailStep,
	);
	const { pending, token } = readMailStepParams(search, hash);
	const [view, setView] = useState<MailStepView>(
		pending.length === 0
			? "startAgain"
			: token.length > 0
				? "confirm"
				: "address",
	);
	const [email, setEmail] = useState("");
	const [emailError, setEmailError] = useState("");
	const [submitting, setSubmitting] = useState(false);
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(t("login.externalAuthConfirmEmailTitle"));

	async function requestMail(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const address = email.trim();
		const validation = emailSchema.safeParse(address);
		if (!validation.success) {
			setEmailError(t(validation.error.issues[0]?.message ?? ""));
			return;
		}
		setSubmitting(true);
		try {
			await externalAuthService.requestMailStep({ pending, email: address });
			setView("sent");
		} catch (error) {
			if (isExternalSignInGone(error)) {
				setView("startAgain");
				return;
			}
			handleApiError(error);
		} finally {
			setSubmitting(false);
		}
	}

	async function confirm() {
		setSubmitting(true);
		try {
			const answer = await confirmExternalMailStep(pending, token);
			switch (answer.status) {
				case "authenticated":
					toast.success(t("login.loginSuccess"));
					leaveForReturnTarget(navigate, answer.return_path);
					return;
				case "password_change_required":
					navigate(accountPaths.forcePasswordChange, { replace: true });
					return;
				case "access_review_required":
					navigate(accountPaths.accessReview, { replace: true });
					return;
				case "sign_in_to_link":
					toast.info(t("login.externalAuthSignInToLink"));
					navigate(externalAuthLinkPath(pending), { replace: true });
					return;
				case "paste_in_starting_window":
					setView("paste");
					return;
			}
		} catch (error) {
			if (isExternalSignInGone(error)) {
				setView("startAgain");
				return;
			}
			handleApiError(error);
		} finally {
			setSubmitting(false);
		}
	}

	const copy = {
		address: {
			title: t("login.externalAuthConfirmEmailTitle"),
			description: t("login.externalAuthConfirmEmailDescription"),
		},
		sent: {
			title: t("login.externalAuthConfirmEmailSentTitle"),
			description: t("login.externalAuthConfirmEmailSentDescription"),
		},
		confirm: {
			title: t("login.externalAuthConfirmEmailLinkTitle"),
			description: t("login.externalAuthConfirmEmailLinkDescription"),
		},
		paste: {
			title: t("login.externalAuthConfirmEmailPasteTitle"),
			description: t("login.externalAuthConfirmEmailPasteDescription"),
		},
		startAgain: {
			title: t("login.externalAuthStartAgainTitle"),
			description: t("login.externalAuthStartAgainDescription"),
		},
	}[view];

	const heroHeadline =
		view === "startAgain"
			? {
					greeting: t("login.externalAuthStartAgainHeroGreeting"),
					titleMain: t("login.externalAuthStartAgainHeroTitleMain"),
					titleAccent: t("login.externalAuthStartAgainHeroTitleAccent"),
				}
			: {
					greeting: t("login.externalAuthConfirmEmailHeroGreeting"),
					titleMain: t("login.externalAuthConfirmEmailHeroTitleMain"),
					titleAccent: t("login.externalAuthConfirmEmailHeroTitleAccent"),
				};
	const heroDescription =
		view === "startAgain"
			? t("login.externalAuthStartAgainHeroDescription")
			: t("login.externalAuthConfirmEmailHeroDescription");

	return (
		<PublicEntryShell branding={branding} title={brandTitle} variant="auth">
			<main className={authEntryMainClassName}>
				<LoginHero headline={heroHeadline} description={heroDescription} />
				<AuthFormCard title={copy.title} description={copy.description}>
					{view === "address" ? (
						<form className="mt-7 grid gap-4" onSubmit={requestMail} noValidate>
							<AuthIconTextField
								id="external-auth-email"
								label={t("login.email")}
								icon="EnvelopeSimple"
								type="email"
								autoComplete="email"
								placeholder={t("login.emailPlaceholder")}
								value={email}
								error={emailError}
								disabled={submitting}
								onChange={(value) => {
									setEmail(value);
									setEmailError("");
								}}
							/>
							<Button
								type="submit"
								disabled={submitting || email.trim().length === 0}
								className={authPrimaryButtonClassName}
							>
								<Icon
									name={submitting ? "Spinner" : "EnvelopeSimple"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{t("login.externalAuthConfirmEmailSubmit")}
							</Button>
						</form>
					) : null}
					{view === "confirm" ? (
						<div className="mt-7 grid gap-3">
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								disabled={submitting}
								onClick={() => void confirm()}
							>
								<Icon
									name={submitting ? "Spinner" : "Check"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{t("login.externalAuthConfirmEmailLinkSubmit")}
							</Button>
						</div>
					) : null}
					<div className="mt-3 grid gap-3">
						<Button
							type="button"
							variant="outline"
							className={authSecondaryButtonClassName}
							onClick={() => navigate(publicPaths.login)}
						>
							<Icon name="SignIn" className="size-4" />
							{t("login.backToLogin")}
						</Button>
					</div>
				</AuthFormCard>
			</main>
			<PublicFooter showBanner={false} />
		</PublicEntryShell>
	);
}
