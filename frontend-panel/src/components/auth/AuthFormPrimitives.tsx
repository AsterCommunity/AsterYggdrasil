import type { ComponentProps, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BrandMark } from "@/components/layout/BrandMark";
import { Icon, type IconName } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

export const authEntryMainClassName =
	"app-route-transition mx-auto grid w-full max-w-[92rem] flex-1 items-center gap-10 px-4 py-10 sm:px-8 lg:px-12 xl:grid-cols-[minmax(0,1fr)_minmax(420px,470px)]";

export const authInputClassName =
	"h-12 rounded-xl border border-border/70 bg-card/75 text-foreground placeholder:text-muted-foreground focus-visible:border-primary/50 focus-visible:bg-card focus-visible:ring-3 focus-visible:ring-primary/15 dark:bg-input/30";

export const authPrimaryButtonClassName =
	"h-12 w-full rounded-full border-0 bg-primary text-base font-semibold text-primary-foreground shadow-none hover:bg-primary/90 disabled:bg-primary/50 disabled:text-primary-foreground/70";

export const authSecondaryButtonClassName =
	"h-12 rounded-xl border border-border/70 bg-card/60 text-foreground shadow-none hover:bg-card disabled:text-muted-foreground";

export function AuthFormCard({
	children,
	className,
	description,
	showHeader = false,
	title,
}: {
	children: ReactNode;
	className?: string;
	description: ReactNode;
	/** Render the title and description visibly in the card body instead of only for screen readers. */
	showHeader?: boolean;
	title: string;
}) {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);

	return (
		<section
			className={cn(
				"auth-card-transition relative mx-auto w-full max-w-[470px] rounded-[1.75rem] bg-card/90 p-6 backdrop-blur-xl sm:p-8",
				className,
			)}
		>
			<div className="flex flex-col items-center text-center">
				<div className="flex items-center justify-center gap-2.5">
					<BrandMark
						branding={branding}
						className="size-9 shrink-0 object-contain"
						wordmarkClassName="h-9 max-w-48"
					/>
					<span className="text-xl font-semibold tracking-normal text-foreground">
						{branding.title || t("brand.name")}
					</span>
				</div>
				<p className="mt-1 text-xs text-muted-foreground">
					{t("login.cardBrandSubtitle")}
				</p>
			</div>
			{showHeader ? (
				<div className="mt-6 text-center">
					<h1 className="text-xl font-semibold tracking-normal text-foreground">
						{title}
					</h1>
					<p className="mt-2 text-sm leading-6 text-muted-foreground">
						{description}
					</p>
				</div>
			) : (
				<>
					<h1 className="sr-only">{title}</h1>
					<p className="sr-only">{description}</p>
				</>
			)}
			{children}
		</section>
	);
}

export function AuthIconTextField({
	autoComplete,
	disabled = false,
	error,
	icon,
	id,
	label,
	maxLength,
	minLength,
	onChange,
	placeholder,
	type = "text",
	value,
}: {
	autoComplete: string;
	disabled?: boolean;
	error?: string;
	icon: IconName;
	id: string;
	label: string;
	maxLength?: number;
	minLength?: number;
	onChange: (value: string) => void;
	placeholder: string;
	type?: ComponentProps<typeof Input>["type"];
	value: string;
}) {
	return (
		<div className="grid gap-2">
			<Label htmlFor={id} className="sr-only">
				{label}
			</Label>
			<div className="relative">
				<Icon
					name={icon}
					className="absolute top-1/2 left-4 size-4 -translate-y-1/2 text-muted-foreground"
				/>
				<Input
					id={id}
					type={type}
					value={value}
					onChange={(event) => onChange(event.currentTarget.value)}
					autoComplete={autoComplete}
					disabled={disabled}
					minLength={minLength}
					maxLength={maxLength}
					placeholder={placeholder}
					className={cn(authInputClassName, "pr-4 pl-11")}
					aria-invalid={Boolean(error)}
					aria-describedby={error ? `${id}-error` : undefined}
					required
				/>
			</div>
			<AuthFormFieldError id={`${id}-error`} message={error} />
		</div>
	);
}

export function AuthPasswordField({
	aside,
	autoComplete,
	description,
	disabled = false,
	error,
	id,
	label,
	maxLength,
	onChange,
	onToggleShowPassword,
	placeholder,
	showPassword,
	value,
}: {
	aside?: ReactNode;
	autoComplete: string;
	description?: string;
	disabled?: boolean;
	error?: string;
	id: string;
	label: string;
	maxLength?: number;
	onChange: (value: string) => void;
	onToggleShowPassword?: () => void;
	placeholder: string;
	showPassword: boolean;
	value: string;
}) {
	const { t } = useTranslation();
	return (
		<div className="grid gap-2">
			<div className="flex items-center justify-between gap-3">
				<Label htmlFor={id} className="sr-only">
					{label}
				</Label>
				{aside ? <div className="ml-auto">{aside}</div> : null}
			</div>
			<div className="relative">
				<Icon
					name="Lock"
					className="absolute top-1/2 left-4 size-4 -translate-y-1/2 text-muted-foreground"
				/>
				<Input
					id={id}
					type={showPassword ? "text" : "password"}
					value={value}
					onChange={(event) => onChange(event.currentTarget.value)}
					autoComplete={autoComplete}
					disabled={disabled}
					placeholder={placeholder}
					maxLength={maxLength}
					className={cn(
						authInputClassName,
						onToggleShowPassword ? "pr-11 pl-11" : "pr-4 pl-11",
					)}
					aria-invalid={Boolean(error)}
					aria-describedby={
						error
							? `${id}-error`
							: description
								? `${id}-description`
								: undefined
					}
					required
				/>
				{onToggleShowPassword ? (
					<button
						type="button"
						className="absolute top-1/2 right-3 flex size-6 -translate-y-1/2 items-center justify-center rounded-md bg-transparent text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-primary/20"
						onClick={onToggleShowPassword}
						disabled={disabled}
						aria-label={
							showPassword ? t("login.hidePassword") : t("login.showPassword")
						}
					>
						<Icon name={showPassword ? "EyeSlash" : "Eye"} className="size-4" />
					</button>
				) : null}
			</div>
			{error ? (
				<AuthFormFieldError id={`${id}-error`} message={error} />
			) : description ? (
				<p
					id={`${id}-description`}
					className="text-xs leading-5 text-muted-foreground"
				>
					{description}
				</p>
			) : null}
		</div>
	);
}

export function AuthFormFieldError({
	id,
	message,
	tone = "plain",
}: {
	id: string;
	message?: string;
	tone?: "plain" | "panel";
}) {
	if (!message) return null;
	return (
		<p
			id={id}
			className={cn(
				"flex items-start gap-2 text-xs leading-5 text-destructive",
				tone === "panel" &&
					"rounded-xl bg-destructive/10 px-3 py-2 text-destructive",
			)}
		>
			<Icon
				name="CircleAlert"
				className={cn(
					"mt-0.5 shrink-0",
					tone === "panel" ? "size-4" : "size-3.5",
				)}
			/>
			<span>{message}</span>
		</p>
	);
}
