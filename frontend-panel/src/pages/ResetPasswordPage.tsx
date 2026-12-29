import { type FormEvent, useEffect, useReducer } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { z } from "zod/v4";
import {
	AuthFormCard,
	AuthIconTextField,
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
import {
	confirmPasswordRequiredSchema,
	emailSchema,
	passwordSchema,
} from "@/lib/validation";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { authService } from "@/services/authService";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

/** `checking`: the link is being previewed; `invalid`: it cannot reset any more. */
type ResetStatus = "checking" | "form" | "invalid";

type ResetPasswordState = {
	confirmPassword: string;
	confirmPasswordError: string | null;
	email: string;
	emailError: string | null;
	password: string;
	passwordError: string | null;
	/** The reset also removes passkeys, linked sign-ins and launcher sessions. */
	removesCredentials: boolean;
	showPassword: boolean;
	status: ResetStatus;
	submitting: boolean;
};

type ResetPasswordAction =
	| { type: "email"; value: string; error: string | null }
	| {
			type: "password";
			value: string;
			passwordError: string | null;
			confirmPasswordError: string | null;
	  }
	| { type: "confirmPassword"; value: string; error: string | null }
	| { type: "requestError"; error: string | null }
	| {
			type: "confirmErrors";
			password: string | null;
			confirmPassword: string | null;
	  }
	| { type: "togglePassword" }
	| { type: "submitting"; value: boolean }
	| { type: "status"; value: ResetStatus }
	| { type: "previewed"; removesCredentials: boolean };

const initialState: ResetPasswordState = {
	confirmPassword: "",
	confirmPasswordError: null,
	email: "",
	emailError: null,
	password: "",
	passwordError: null,
	removesCredentials: false,
	showPassword: false,
	status: "form",
	submitting: false,
};

const resetPasswordSchema = z
	.object({
		password: passwordSchema,
		confirmPassword: confirmPasswordRequiredSchema,
	})
	.refine((value) => value.password === value.confirmPassword, {
		path: ["confirmPassword"],
		message: "login.passwordMismatch",
	});

function firstIssueMessage(result: z.ZodSafeParseResult<unknown>) {
	return result.success ? null : (result.error.issues[0]?.message ?? "");
}

function reducer(
	state: ResetPasswordState,
	action: ResetPasswordAction,
): ResetPasswordState {
	switch (action.type) {
		case "email":
			return { ...state, email: action.value, emailError: action.error };
		case "password":
			return {
				...state,
				password: action.value,
				passwordError: action.passwordError,
				confirmPasswordError: action.confirmPasswordError,
			};
		case "confirmPassword":
			return {
				...state,
				confirmPassword: action.value,
				confirmPasswordError: action.error,
			};
		case "requestError":
			return { ...state, emailError: action.error };
		case "confirmErrors":
			return {
				...state,
				passwordError: action.password,
				confirmPasswordError: action.confirmPassword,
			};
		case "togglePassword":
			return { ...state, showPassword: !state.showPassword };
		case "submitting":
			return { ...state, submitting: action.value };
		case "status":
			return { ...state, status: action.value };
		case "previewed":
			return {
				...state,
				removesCredentials: action.removesCredentials,
				status: "form",
			};
	}
}

export default function ResetPasswordPage() {
	const { t } = useTranslation();
	const { hash } = useLocation();
	const navigate = useNavigate();
	const confirmPasswordReset = useAuthStore(
		(state) => state.confirmPasswordReset,
	);
	const branding = useFrontendConfigStore((state) => state.branding);
	const mailLinksAvailable = useFrontendConfigStore(
		(state) => state.mailLinksAvailable,
	);
	const token = readLinkToken(hash);
	const [state, dispatch] = useReducer(reducer, {
		...initialState,
		status: token.length > 0 ? "checking" : "form",
	});
	const {
		confirmPassword,
		confirmPasswordError,
		email,
		emailError,
		password,
		passwordError,
		removesCredentials,
		showPassword,
		status,
		submitting,
	} = state;
	const isConfirmMode = token.length > 0;
	const brandTitle = branding.title || t("brand.name");

	usePageTitle(
		isConfirmMode ? t("login.resetPasswordTitle") : t("login.forgotPassword"),
	);

	useEffect(() => {
		if (!token) return;
		let cancelled = false;
		authService
			.previewPasswordReset(token)
			.then((preview) => {
				if (cancelled) return;
				if (preview === "link_not_valid") {
					dispatch({ type: "status", value: "invalid" });
					return;
				}
				dispatch({
					type: "previewed",
					removesCredentials: preview === "removes_credentials",
				});
			})
			.catch(() => {
				// The confirmation checks the link again and answers for itself.
				if (!cancelled) {
					dispatch({ type: "previewed", removesCredentials: false });
				}
			});
		return () => {
			cancelled = true;
		};
	}, [token]);

	async function submitRequest(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const result = emailSchema.safeParse(email);
		if (!result.success) {
			dispatch({
				type: "requestError",
				error: result.error.issues[0]?.message ?? "",
			});
			toast.error(t("login.validationFailed"));
			return;
		}

		dispatch({ type: "requestError", error: null });
		dispatch({ type: "submitting", value: true });
		try {
			await authService.requestPasswordReset({ email: result.data });
			toast.success(t("login.passwordResetRequested"));
			navigate(publicPaths.login, { replace: true });
		} catch (error) {
			toast.error(getApiErrorMessage(error));
		} finally {
			dispatch({ type: "submitting", value: false });
		}
	}

	async function submitConfirm(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (status !== "form") return;

		const result = resetPasswordSchema.safeParse({
			password,
			confirmPassword,
		});
		if (!result.success) {
			dispatch({
				type: "confirmErrors",
				password: firstIssueMessage(passwordSchema.safeParse(password)),
				confirmPassword:
					firstIssueMessage(
						confirmPasswordRequiredSchema.safeParse(confirmPassword),
					) ?? (password === confirmPassword ? null : "login.passwordMismatch"),
			});
			toast.error(t("login.validationFailed"));
			return;
		}

		dispatch({
			type: "confirmErrors",
			password: null,
			confirmPassword: null,
		});
		dispatch({ type: "submitting", value: true });
		try {
			const signedIn = await confirmPasswordReset(token, result.data.password);
			// Signed in, the session is restricted to the access review first.
			navigate(
				signedIn
					? accountPaths.accessReview
					: `${publicPaths.login}?password_reset=success`,
				{ replace: true },
			);
		} catch (error) {
			if (error instanceof ApiError && error.code === "auth.link_not_valid") {
				dispatch({ type: "status", value: "invalid" });
				return;
			}
			toast.error(getApiErrorMessage(error));
		} finally {
			dispatch({ type: "submitting", value: false });
		}
	}

	const title = isConfirmMode
		? status === "invalid"
			? t("login.resetPasswordInvalidTitle")
			: t("login.resetPasswordTitle")
		: t("login.forgotPassword");
	const description = isConfirmMode
		? status === "invalid"
			? t("login.resetPasswordInvalidDescription")
			: t("login.resetPasswordDescription")
		: mailLinksAvailable
			? t("login.passwordResetRequestDescription")
			: t("login.passwordResetUnavailableDescription");
	const heroHeadline =
		isConfirmMode && status === "invalid"
			? {
					greeting: t("login.resetPasswordInvalidHeroGreeting"),
					titleMain: t("login.resetPasswordInvalidHeroTitleMain"),
					titleAccent: t("login.resetPasswordInvalidHeroTitleAccent"),
				}
			: isConfirmMode
				? {
						greeting: t("login.resetPasswordHeroGreeting"),
						titleMain: t("login.resetPasswordHeroTitleMain"),
						titleAccent: t("login.resetPasswordHeroTitleAccent"),
					}
				: {
						greeting: t("login.passwordResetHeroGreeting"),
						titleMain: t("login.passwordResetHeroTitleMain"),
						titleAccent: t("login.passwordResetHeroTitleAccent"),
					};
	const heroDescription =
		isConfirmMode && status === "invalid"
			? t("login.resetPasswordInvalidHeroDescription")
			: isConfirmMode
				? t("login.resetPasswordHeroDescription")
				: mailLinksAvailable
					? t("login.passwordResetHeroDescription")
					: t("login.passwordResetUnavailableHeroDescription");

	return (
		<PublicEntryShell
			branding={branding}
			title={brandTitle}
			variant="auth"
			hideLanguageOnMobile
		>
			<main className={authEntryMainClassName}>
				<LoginHero headline={heroHeadline} description={heroDescription} />
				<AuthFormCard title={title} description={description}>
					{isConfirmMode && status === "checking" ? (
						<div className="mt-7 flex justify-center">
							<Icon
								name="Spinner"
								className="size-5 animate-spin text-muted-foreground"
							/>
						</div>
					) : isConfirmMode && status === "invalid" ? (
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
								onClick={() => navigate(publicPaths.resetPassword)}
							>
								<Icon name="EnvelopeSimple" className="size-4" />
								{t("login.requestNewResetLink")}
							</Button>
						</div>
					) : isConfirmMode ? (
						<form className="mt-7 grid gap-4" onSubmit={submitConfirm}>
							{removesCredentials ? (
								<p
									role="note"
									className="rounded-md bg-destructive/10 p-3 text-sm leading-6 text-destructive"
								>
									{t("login.resetPasswordRemovesCredentials")}
								</p>
							) : null}
							<AuthPasswordField
								id="reset-password"
								label={t("login.password")}
								value={password}
								error={passwordError ? t(passwordError) : undefined}
								showPassword={showPassword}
								autoComplete="new-password"
								placeholder={t("login.passwordPlaceholder")}
								maxLength={128}
								onChange={(value) => {
									dispatch({
										type: "password",
										value,
										passwordError: firstIssueMessage(
											passwordSchema.safeParse(value),
										),
										confirmPasswordError: confirmPassword
											? value === confirmPassword
												? null
												: "login.passwordMismatch"
											: confirmPasswordError,
									});
								}}
								onToggleShowPassword={() =>
									dispatch({ type: "togglePassword" })
								}
							/>
							<AuthPasswordField
								id="reset-confirm-password"
								label={t("login.confirmPassword")}
								value={confirmPassword}
								error={
									confirmPasswordError ? t(confirmPasswordError) : undefined
								}
								showPassword={showPassword}
								autoComplete="new-password"
								placeholder={t("login.confirmPasswordPlaceholder")}
								maxLength={128}
								onChange={(value) => {
									dispatch({
										type: "confirmPassword",
										value,
										error:
											firstIssueMessage(
												confirmPasswordRequiredSchema.safeParse(value),
											) ??
											(value === password ? null : "login.passwordMismatch"),
									});
								}}
							/>
							<Button
								type="submit"
								disabled={
									submitting ||
									!resetPasswordSchema.safeParse({
										password,
										confirmPassword,
									}).success
								}
								className={authPrimaryButtonClassName}
							>
								<Icon
									name={submitting ? "Spinner" : "Key"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{submitting
									? t("login.resetPasswordSubmitting")
									: t("login.resetPasswordSubmit")}
							</Button>
						</form>
					) : !mailLinksAvailable ? (
						<div className="mt-7 grid gap-3">
							<Button
								type="button"
								className={authPrimaryButtonClassName}
								onClick={() => navigate(publicPaths.login)}
							>
								<Icon name="SignIn" className="size-4" />
								{t("login.backToLogin")}
							</Button>
						</div>
					) : (
						<form className="mt-7 grid gap-4" onSubmit={submitRequest}>
							<AuthIconTextField
								id="reset-email"
								label={t("login.email")}
								value={email}
								error={emailError ? t(emailError) : undefined}
								icon="EnvelopeSimple"
								type="email"
								autoComplete="email"
								placeholder={t("login.emailPlaceholder")}
								onChange={(nextEmail) => {
									dispatch({
										type: "email",
										value: nextEmail,
										error: emailError
											? firstIssueMessage(emailSchema.safeParse(nextEmail))
											: emailError,
									});
								}}
							/>
							<Button
								type="submit"
								disabled={submitting || !emailSchema.safeParse(email).success}
								className={authPrimaryButtonClassName}
							>
								<Icon
									name={submitting ? "Spinner" : "EnvelopeSimple"}
									className={submitting ? "size-4 animate-spin" : "size-4"}
								/>
								{submitting
									? t("login.passwordResetRequestSubmitting")
									: t("login.passwordResetRequestSubmit")}
							</Button>
							<p className="text-center text-sm text-muted-foreground">
								<Link
									to={publicPaths.login}
									className="font-semibold text-primary underline-offset-4 hover:underline"
								>
									{t("login.backToLogin")}
								</Link>
							</p>
						</form>
					)}
				</AuthFormCard>
			</main>
			<PublicFooter showBanner={false} />
		</PublicEntryShell>
	);
}
