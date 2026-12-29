import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
	AuthFormCard,
	AuthPasswordField,
	authEntryMainClassName,
	authPrimaryButtonClassName,
	authSecondaryButtonClassName,
} from "@/components/auth/AuthFormPrimitives";
import { LoginHero } from "@/components/auth/LoginHero";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { usePageTitle } from "@/hooks/usePageTitle";
import { readLinkToken } from "@/lib/linkToken";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/**
 * The page an activation mail links to: the account's password proves the
 * owner of the link, activates the account and signs it in.
 */
export default function ActivateAccountPage() {
	const { t } = useTranslation();
	const { hash } = useLocation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const activateAccount = useAuthStore((state) => state.activateAccount);
	const token = readLinkToken(hash);
	const [password, setPassword] = useState("");
	const [showPassword, setShowPassword] = useState(false);
	const [submitting, setSubmitting] = useState(false);
	const [linkNotValid, setLinkNotValid] = useState(token.length === 0);
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(t("login.activateTitle"));

	async function submit(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (linkNotValid || password.length === 0) return;
		setSubmitting(true);
		try {
			await activateAccount(token, password);
			toast.success(t("login.activationSuccess"));
			navigate(accountPaths.home, { replace: true });
		} catch (error) {
			if (error instanceof ApiError && error.code === "auth.link_not_valid") {
				setLinkNotValid(true);
				return;
			}
			toast.error(getApiErrorMessage(error));
		} finally {
			setSubmitting(false);
		}
	}

	const heroHeadline = linkNotValid
		? {
				greeting: t("login.activateInvalidHeroGreeting"),
				titleMain: t("login.activateInvalidHeroTitleMain"),
				titleAccent: t("login.activateInvalidHeroTitleAccent"),
			}
		: {
				greeting: t("login.activateHeroGreeting"),
				titleMain: t("login.activateHeroTitleMain"),
				titleAccent: t("login.activateHeroTitleAccent"),
			};
	const heroDescription = linkNotValid
		? t("login.activateInvalidHeroDescription")
		: t("login.activateHeroDescription");

	return (
		<PublicEntryShell branding={branding} title={brandTitle} variant="auth">
			<main className={authEntryMainClassName}>
				<LoginHero headline={heroHeadline} description={heroDescription} />
				<AuthFormCard
					title={
						linkNotValid
							? t("login.activateInvalidTitle")
							: t("login.activateTitle")
					}
					description={
						linkNotValid
							? t("login.activateInvalidDescription")
							: t("login.activateDescription")
					}
				>
					{linkNotValid ? (
						<div className="mt-7 grid gap-3">
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								onClick={() => navigate(publicPaths.login)}
							>
								<Icon name="SignIn" className="size-4" />
								{t("login.backToLogin")}
							</Button>
							<Button
								type="button"
								variant="outline"
								className={authSecondaryButtonClassName}
								onClick={() => navigate(publicPaths.register)}
							>
								<Icon name="User" className="size-4" />
								{t("login.activateRegisterAgain")}
							</Button>
						</div>
					) : (
						<form className="mt-7 grid gap-4" onSubmit={submit}>
							<AuthPasswordField
								id="activate-password"
								label={t("login.password")}
								value={password}
								showPassword={showPassword}
								autoComplete="current-password"
								placeholder={t("login.passwordPlaceholder")}
								maxLength={128}
								onChange={setPassword}
								onToggleShowPassword={() => setShowPassword((value) => !value)}
							/>
							<Button
								type="submit"
								disabled={submitting || password.length === 0}
								className={authPrimaryButtonClassName}
							>
								<Icon
									name={submitting ? "Spinner" : "Check"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{t("login.activateSubmit")}
							</Button>
						</form>
					)}
				</AuthFormCard>
			</main>
			<PublicFooter showBanner={false} />
		</PublicEntryShell>
	);
}
