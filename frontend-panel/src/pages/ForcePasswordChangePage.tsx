import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
	AuthFormCard,
	authPrimaryButtonClassName,
	authSecondaryButtonClassName,
} from "@/components/auth/AuthFormPrimitives";
import { LoginEntryFooter } from "@/components/auth/LoginEntryFooter";
import { PasswordChangeForm } from "@/components/auth/PasswordChangeForm";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { useAuthRedirectToast } from "@/hooks/useAuthRedirectToast";
import { usePageTitle } from "@/hooks/usePageTitle";
import { Loading } from "@/router/Loading";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

export default function ForcePasswordChangePage() {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const branding = useFrontendConfigStore((state) => state.branding);
	const checking = useAuthStore((state) => state.checking);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const logout = useAuthStore((state) => state.logout);
	const mustChangePassword = useAuthStore(
		(state) => state.user?.must_change_password ?? false,
	);
	const hasPassword = useAuthStore((state) => state.user?.has_password ?? true);
	const [signingOut, setSigningOut] = useState(false);
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(
		t(
			hasPassword
				? "login.forcePasswordChangeTitle"
				: "login.forceFirstPasswordTitle",
		),
	);
	useAuthRedirectToast();

	if (checking) return <Loading surface="public" />;
	if (!isAuthenticated) return <Navigate to={publicPaths.login} replace />;
	if (!mustChangePassword) {
		return <Navigate to={accountPaths.home} replace />;
	}

	async function signOut() {
		setSigningOut(true);
		try {
			await logout();
			navigate(publicPaths.login, { replace: true });
		} catch (error) {
			handleApiError(error);
		} finally {
			setSigningOut(false);
		}
	}

	return (
		<PublicEntryShell
			branding={branding}
			title={brandTitle}
			tagline={t("brand.tagline")}
			variant="auth"
		>
			<main className="app-route-transition mx-auto flex w-full max-w-[36rem] flex-1 items-center px-4 py-8 sm:px-8">
				<AuthFormCard
					title={t(
						hasPassword
							? "login.forcePasswordChangeTitle"
							: "login.forceFirstPasswordTitle",
					)}
					description={t(
						hasPassword
							? "login.forcePasswordChangeDescription"
							: "login.forceFirstPasswordDescription",
					)}
				>
					<PasswordChangeForm
						idPrefix="force"
						submitLabel={t(
							hasPassword
								? "login.forcePasswordChangeSubmit"
								: "login.forceFirstPasswordSubmit",
						)}
						submitClassName={`w-full ${authPrimaryButtonClassName}`}
						mode={hasPassword ? "change" : "first"}
						onChanged={() => {
							toast.success(
								t(
									hasPassword
										? "login.forcePasswordChangeSuccess"
										: "login.forceFirstPasswordSuccess",
								),
							);
							navigate(accountPaths.home, { replace: true });
						}}
					/>
					<div className="mt-5 border-black/10 border-t pt-4 dark:border-white/10">
						<Button
							type="button"
							variant="outline"
							className={`w-full ${authSecondaryButtonClassName}`}
							disabled={signingOut}
							onClick={() => void signOut()}
						>
							<Icon
								name={signingOut ? "Spinner" : "SignOut"}
								className={signingOut ? "size-4 animate-spin" : "size-4"}
							/>
							{t("nav.logout")}
						</Button>
					</div>
				</AuthFormCard>
			</main>

			<LoginEntryFooter brandTitle={brandTitle} />
		</PublicEntryShell>
	);
}
