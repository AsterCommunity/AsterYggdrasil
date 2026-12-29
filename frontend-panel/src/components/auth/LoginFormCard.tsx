import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import {
	AuthFormCard,
	AuthFormFieldError,
	AuthIconTextField,
	AuthPasswordField,
	authPrimaryButtonClassName,
	authSecondaryButtonClassName,
} from "@/components/auth/AuthFormPrimitives";
import { CaptchaField } from "@/components/auth/CaptchaField";
import { Button } from "@/components/ui/button";
import { Icon, type IconName } from "@/components/ui/icon";
import {
	externalAuthKindIconPath,
	normalizeExternalAuthIconUrl,
} from "@/lib/externalAuthProviders";
import { cn } from "@/lib/utils";
import { publicPaths } from "@/router/routePaths";
import type { ExternalAuthPublicProvider } from "@/types/api";
import { PasswordStrengthMeter } from "./PasswordStrengthMeter";

type LoginFormField =
	| "identifier"
	| "username"
	| "email"
	| "password"
	| "confirmPassword"
	| "acceptedTerms";

type LoginFormErrors = Partial<Record<LoginFormField, string>>;

type LoginMode = "account" | "external" | "passkey";

const LOGIN_TABS: ReadonlyArray<{
	icon: IconName;
	id: LoginMode;
	labelKey: string;
}> = [
	{ id: "account", icon: "EnvelopeSimple", labelKey: "login.tabAccount" },
	{ id: "external", icon: "User", labelKey: "login.tabExternal" },
	{ id: "passkey", icon: "Key", labelKey: "login.tabPasskey" },
];

export type LoginFormCardProps = {
	isRegister: boolean;
	usesAccountCreationForm: boolean;
	cardTitle: string;
	cardDescription: string;
	identifier: string;
	username: string;
	email: string;
	password: string;
	confirmPassword: string;
	errors: LoginFormErrors;
	showPassword: boolean;
	acceptedTerms: boolean;
	visibleProviders: ExternalAuthPublicProvider[];
	externalLoadingKey: string | null;
	loading: boolean;
	passkeySubmitting: boolean;
	passkeySupported: boolean;
	showPasskeyLogin: boolean;
	/** Offer "forgot password" (a reset link by mail). */
	showPasswordReset: boolean;
	submitDisabled: boolean;
	submitLabel: string;
	passwordScore: number;
	passwordStrengthLabel: string;
	allowUserRegistration: boolean;
	captchaAnswer: string;
	captchaImageBase64: string | null;
	captchaLoadError: string | null;
	captchaLoading: boolean;
	captchaRequired: boolean;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
	onCaptchaAnswerChange: (value: string) => void;
	onCaptchaRefresh: () => void;
	onIdentifierChange: (value: string) => void;
	onUsernameChange: (value: string) => void;
	onEmailChange: (value: string) => void;
	onPasswordChange: (value: string) => void;
	onConfirmPasswordChange: (value: string) => void;
	onToggleShowPassword: () => void;
	onAcceptedTermsChange: (value: boolean) => void;
	onPasskeyLogin: () => void;
	onExternalLogin: (provider: ExternalAuthPublicProvider) => void;
	onResetAccountOptions: () => void;
};

export function LoginFormCard(props: LoginFormCardProps) {
	const {
		allowUserRegistration,
		cardDescription,
		cardTitle,
		isRegister,
		loading,
		onResetAccountOptions,
		onSubmit,
		submitDisabled,
		submitLabel,
		usesAccountCreationForm,
	} = props;
	const { t } = useTranslation();
	const [mode, setMode] = useState<LoginMode>("account");
	const showTabs = !isRegister;

	return (
		<AuthFormCard
			key={isRegister ? "register" : "login"}
			title={cardTitle}
			description={cardDescription}
		>
			{showTabs ? (
				<div className="mt-6 grid grid-cols-3 gap-1 rounded-xl bg-secondary/55 p-1">
					{LOGIN_TABS.map((tab) => {
						const active = mode === tab.id;
						return (
							<button
								key={tab.id}
								type="button"
								aria-pressed={active}
								onClick={() => setMode(tab.id)}
								className={cn(
									"inline-flex h-10 min-w-0 items-center justify-center gap-1.5 rounded-lg px-2 text-xs font-medium transition-colors sm:text-sm",
									active
										? "bg-card text-primary shadow-xs"
										: "text-muted-foreground hover:text-foreground",
								)}
							>
								<Icon name={tab.icon} className="size-4 shrink-0" />
								<span className="truncate">{t(tab.labelKey)}</span>
							</button>
						);
					})}
				</div>
			) : null}

			{showTabs && mode === "external" ? (
				<ExternalLoginPane {...props} />
			) : showTabs && mode === "passkey" ? (
				<PasskeyLoginPane {...props} />
			) : (
				<form className="mt-5 grid gap-4" onSubmit={onSubmit} noValidate>
					{usesAccountCreationForm ? (
						<AccountCreationFields {...props} />
					) : (
						<IdentifierField {...props} />
					)}
					<LoginPasswordField {...props} />
					{usesAccountCreationForm ? <RegistrationFields {...props} /> : null}
					<CaptchaPanel {...props} />
					<Button
						type="submit"
						disabled={submitDisabled}
						className={authPrimaryButtonClassName}
					>
						<Icon
							name={loading ? "Spinner" : "SignIn"}
							className={loading ? "size-4 animate-spin" : "size-4"}
						/>
						{submitLabel}
					</Button>
					{!isRegister ? (
						<AuthQuickAlternatives
							externalLoadingKey={props.externalLoadingKey}
							loading={loading}
							visibleProviders={props.visibleProviders}
							onExternalLogin={props.onExternalLogin}
							onMoreMethods={() => setMode("external")}
						/>
					) : null}
					{allowUserRegistration ? (
						<AccountModeLink
							isRegister={isRegister}
							onResetAccountOptions={onResetAccountOptions}
						/>
					) : null}
				</form>
			)}
		</AuthFormCard>
	);
}

function ExternalLoginPane({
	externalLoadingKey,
	loading,
	visibleProviders,
	onExternalLogin,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<div className="mt-7 grid gap-3">
			{visibleProviders.length === 0 ? (
				<div className="rounded-xl bg-secondary/50 px-4 py-6 text-center text-sm text-muted-foreground">
					{t("login.noExternalProviders")}
				</div>
			) : (
				visibleProviders.map((provider) => (
					<Button
						key={provider.key}
						type="button"
						variant="outline"
						className={authSecondaryButtonClassName}
						onClick={() => onExternalLogin(provider)}
						disabled={externalLoadingKey !== null || loading}
					>
						{externalLoadingKey === provider.key ? (
							<Icon name="Spinner" className="size-4 animate-spin" />
						) : (
							<ExternalProviderButtonIcon provider={provider} />
						)}
						{t("login.externalLogin", {
							provider: provider.display_name,
						})}
					</Button>
				))
			)}
		</div>
	);
}

function PasskeyLoginPane({
	loading,
	onPasskeyLogin,
	passkeySubmitting,
	passkeySupported,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<div className="mt-7 grid gap-4">
			<p className="text-sm leading-6 text-muted-foreground">
				{passkeySupported
					? t("login.passkeyPaneDescription")
					: t("login.passkeysUnsupported")}
			</p>
			<Button
				type="button"
				className={authPrimaryButtonClassName}
				onClick={onPasskeyLogin}
				disabled={passkeySubmitting || loading || !passkeySupported}
			>
				<Icon
					name={passkeySubmitting ? "Spinner" : "Key"}
					className={cn("size-4", passkeySubmitting && "animate-spin")}
				/>
				{t("login.passkeyLogin")}
			</Button>
		</div>
	);
}

function AuthQuickAlternatives({
	externalLoadingKey,
	loading,
	visibleProviders,
	onExternalLogin,
	onMoreMethods,
}: {
	externalLoadingKey: string | null;
	loading: boolean;
	visibleProviders: ExternalAuthPublicProvider[];
	onExternalLogin: (provider: ExternalAuthPublicProvider) => void;
	onMoreMethods: () => void;
}) {
	const { t } = useTranslation();
	if (visibleProviders.length === 0) return null;
	return (
		<div className="grid gap-3">
			<div className="flex items-center gap-3 text-xs text-muted-foreground">
				<span className="h-px flex-1 bg-border/70" />
				<span>{t("login.or")}</span>
				<span className="h-px flex-1 bg-border/70" />
			</div>
			<div className="flex flex-wrap items-center justify-center gap-2">
				{visibleProviders.map((provider) => (
					<Button
						key={provider.key}
						type="button"
						variant="outline"
						size="icon"
						aria-label={t("login.externalLogin", {
							provider: provider.display_name,
						})}
						title={provider.display_name}
						className="size-11 rounded-full border-border/70 bg-card/60 shadow-none hover:bg-card"
						onClick={() => onExternalLogin(provider)}
						disabled={externalLoadingKey !== null || loading}
					>
						{externalLoadingKey === provider.key ? (
							<Icon name="Spinner" className="size-4 animate-spin" />
						) : (
							<ExternalProviderButtonIcon provider={provider} />
						)}
					</Button>
				))}
				<button
					type="button"
					onClick={onMoreMethods}
					className="inline-flex h-11 items-center gap-1 rounded-full bg-secondary/55 px-3 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
				>
					{t("login.moreMethods")}
					<Icon name="CaretDown" className="size-3.5" />
				</button>
			</div>
		</div>
	);
}

function CaptchaPanel({
	captchaAnswer,
	captchaImageBase64,
	captchaLoadError,
	captchaLoading,
	captchaRequired,
	loading,
	onCaptchaAnswerChange,
	onCaptchaRefresh,
}: LoginFormCardProps) {
	if (!captchaRequired) return null;
	return (
		<CaptchaField
			answer={captchaAnswer}
			disabled={loading}
			imageBase64={captchaImageBase64}
			loading={captchaLoading}
			loadError={captchaLoadError}
			onAnswerChange={onCaptchaAnswerChange}
			onRefresh={onCaptchaRefresh}
		/>
	);
}

function AccountCreationFields({
	email,
	errors,
	onEmailChange,
	onUsernameChange,
	username,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<>
			<AuthIconTextField
				id="username"
				label={t("login.username")}
				value={username}
				error={errors.username && t(errors.username)}
				icon="User"
				autoComplete="username"
				placeholder={t("login.usernamePlaceholder")}
				minLength={4}
				maxLength={16}
				onChange={onUsernameChange}
			/>
			<AuthIconTextField
				id="email"
				label={t("login.email")}
				value={email}
				error={errors.email && t(errors.email)}
				icon="EnvelopeSimple"
				type="email"
				autoComplete="email"
				placeholder={t("login.emailPlaceholder")}
				onChange={onEmailChange}
			/>
		</>
	);
}

function IdentifierField({
	errors,
	identifier,
	onIdentifierChange,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<AuthIconTextField
			id="identifier"
			label={t("login.identifier")}
			value={identifier}
			error={errors.identifier && t(errors.identifier)}
			icon="User"
			autoComplete="username"
			placeholder={t("login.identifierPlaceholder")}
			onChange={onIdentifierChange}
		/>
	);
}

function LoginPasswordField({
	errors,
	onPasswordChange,
	onToggleShowPassword,
	password,
	showPassword,
	showPasswordReset,
	usesAccountCreationForm,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<AuthPasswordField
			id="password"
			label={t("login.password")}
			value={password}
			error={errors.password && t(errors.password)}
			autoComplete={
				usesAccountCreationForm ? "new-password" : "current-password"
			}
			placeholder={t("login.passwordPlaceholder")}
			maxLength={usesAccountCreationForm ? 128 : undefined}
			showPassword={showPassword}
			aside={
				usesAccountCreationForm || !showPasswordReset ? null : (
					<Link
						to={publicPaths.resetPassword}
						className="text-xs font-semibold text-primary underline-offset-4 hover:underline"
					>
						{t("login.forgotPassword")}
					</Link>
				)
			}
			onChange={onPasswordChange}
			onToggleShowPassword={onToggleShowPassword}
		/>
	);
}

function RegistrationFields({
	acceptedTerms,
	confirmPassword,
	errors,
	isRegister,
	onAcceptedTermsChange,
	onConfirmPasswordChange,
	passwordScore,
	passwordStrengthLabel,
	showPassword,
}: LoginFormCardProps) {
	const { t } = useTranslation();
	return (
		<>
			<AuthPasswordField
				id="confirm-password"
				label={t("login.confirmPassword")}
				value={confirmPassword}
				error={errors.confirmPassword && t(errors.confirmPassword)}
				autoComplete="new-password"
				placeholder={t("login.confirmPasswordPlaceholder")}
				maxLength={128}
				showPassword={showPassword}
				onChange={onConfirmPasswordChange}
			/>
			<PasswordStrengthMeter
				label={t("login.passwordStrength")}
				value={passwordStrengthLabel}
				score={passwordScore}
			/>
			{isRegister ? (
				<TermsField
					checked={acceptedTerms}
					error={errors.acceptedTerms && t(errors.acceptedTerms)}
					onChange={onAcceptedTermsChange}
				/>
			) : null}
		</>
	);
}

function TermsField({
	checked,
	error,
	onChange,
}: {
	checked: boolean;
	error?: string;
	onChange: (value: boolean) => void;
}) {
	const { t } = useTranslation();
	return (
		<>
			<label className="flex items-center gap-3 rounded-xl bg-card/60 p-3 text-sm leading-5 text-foreground/80">
				<input
					type="checkbox"
					checked={checked}
					onChange={(event) => onChange(event.currentTarget.checked)}
					className="peer sr-only"
					aria-invalid={Boolean(error)}
					aria-describedby={error ? "accepted-terms-error" : undefined}
				/>
				<span className="flex size-5 shrink-0 items-center justify-center rounded-md border border-border/80 bg-card text-transparent transition-colors peer-checked:border-primary/40 peer-checked:bg-primary-soft peer-checked:text-primary peer-focus-visible:ring-3 peer-focus-visible:ring-primary/20">
					<Icon name="Check" className="size-3.5" />
				</span>
				<span>{t("login.acceptTerms")}</span>
			</label>
			<AuthFormFieldError id="accepted-terms-error" message={error} />
		</>
	);
}

function AccountModeLink({
	isRegister,
	onResetAccountOptions,
}: {
	isRegister: boolean;
	onResetAccountOptions: () => void;
}) {
	const { t } = useTranslation();
	return (
		<p className="text-center text-sm text-muted-foreground">
			{isRegister ? t("login.hasAccount") : t("login.noAccount")}{" "}
			<Link
				to={isRegister ? publicPaths.login : publicPaths.register}
				className="font-semibold text-primary underline-offset-4 hover:underline"
				onClick={onResetAccountOptions}
			>
				{isRegister ? t("nav.login") : t("login.registerNow")}
			</Link>
		</p>
	);
}

function ExternalProviderButtonIcon({
	provider,
}: {
	provider: ExternalAuthPublicProvider;
}) {
	const configuredIcon = normalizeExternalAuthIconUrl(provider.icon_url);
	const kindIcon = externalAuthKindIconPath(provider.kind);
	const iconPath = configuredIcon || kindIcon;

	return (
		<img
			src={iconPath}
			alt=""
			aria-hidden="true"
			className="size-4 object-contain"
			onError={(event) => {
				if (
					configuredIcon &&
					event.currentTarget.dataset.fallbackTried !== "1"
				) {
					event.currentTarget.dataset.fallbackTried = "1";
					event.currentTarget.src = kindIcon;
				}
			}}
		/>
	);
}
