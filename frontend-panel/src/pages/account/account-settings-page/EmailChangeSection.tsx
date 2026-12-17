import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { RefreshButton } from "@/components/common/RefreshButton";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { handleApiError } from "@/hooks/useApiError";
import { useRecentSignIn } from "@/hooks/useRecentSignIn";
import { cn } from "@/lib/utils";
import { emailSchema } from "@/lib/validation";
import { DetailRow } from "@/pages/account/account-settings-page/settingsSection";
import { authService } from "@/services/authService";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { AuthUserInfo } from "@/types/api";

export function EmailChangeSection({ user }: { user: AuthUserInfo }) {
	const { t } = useTranslation();
	const refreshUser = useAuthStore((state) => state.refreshUser);
	const mailLinksAvailable = useFrontendConfigStore(
		(state) => state.mailLinksAvailable,
	);
	const [newEmail, setNewEmail] = useState("");
	const [error, setError] = useState<string | null>(null);
	const [submitting, setSubmitting] = useState(false);
	const [resending, setResending] = useState(false);
	const [cancelling, setCancelling] = useState(false);
	const [verifying, setVerifying] = useState(false);
	// The server does not tell which address a pending change goes to; this is
	// the one requested from this page, if any.
	const [sentTo, setSentTo] = useState<string | null>(null);
	const { withRecentSignIn, reverifyDialog } = useRecentSignIn();
	const normalizedCurrent = user.email.trim().toLowerCase();
	const normalizedNext = newEmail.trim().toLowerCase();
	const validation = emailSchema.safeParse(newEmail);
	const canSubmit =
		validation.success &&
		normalizedNext.length > 0 &&
		normalizedNext !== normalizedCurrent;
	// Shown only while a change waits: the one asked for here, or one the server says is pending.
	const pending = sentTo !== null || user.email_change_pending;
	const canVerifyCurrent =
		mailLinksAvailable && user.email_standing !== "proven";

	async function submit(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const result = emailSchema.safeParse(newEmail);
		if (!result.success) {
			setError(result.error.issues[0]?.message ?? "");
			return;
		}

		setError(null);
		setSubmitting(true);
		try {
			const outcome = await withRecentSignIn(() =>
				authService.requestEmailChange({ new_email: result.data }),
			);
			if (outcome.status === "cancelled") return;
			if (outcome.value === "same_address") {
				toast.info(t("personalSettings.emailChangeSameAddress"));
				return;
			}
			setSentTo(result.data);
			setNewEmail("");
			toast.success(t("personalSettings.emailChangeRequested"));
		} catch (nextError) {
			handleApiError(nextError);
		} finally {
			setSubmitting(false);
		}
	}

	async function resend() {
		setResending(true);
		try {
			await authService.resendEmailChange();
			toast.success(t("personalSettings.emailChangeResent"));
		} catch (nextError) {
			handleApiError(nextError);
		} finally {
			setResending(false);
		}
	}

	/**
	 * Proves the current address with a link to it: a change to the account's own address. No
	 * recent sign-in is asked for that one, so it does not go through the "confirm it's you" step.
	 */
	async function verifyCurrent() {
		setVerifying(true);
		try {
			const answer = await authService.requestEmailChange({
				new_email: user.email,
			});
			if (answer === "same_address") {
				toast.info(t("personalSettings.emailChangeSameAddress"));
			} else {
				setSentTo(user.email);
				toast.success(t("personalSettings.emailVerifySent"));
			}
			await refreshUser();
		} catch (nextError) {
			handleApiError(nextError);
		} finally {
			setVerifying(false);
		}
	}

	async function cancel() {
		setCancelling(true);
		try {
			const { cancelled } = await authService.cancelEmailChange();
			setSentTo(null);
			await refreshUser();
			if (cancelled) {
				toast.success(t("personalSettings.emailChangeCancelled"));
			} else {
				toast.info(t("personalSettings.emailChangeNothingToCancel"));
			}
		} catch (nextError) {
			handleApiError(nextError);
		} finally {
			setCancelling(false);
		}
	}

	return (
		<div className="rounded-lg border border-border/70 bg-background/55 dark:border-white/10 dark:bg-input/10">
			{reverifyDialog}
			<div className="flex flex-col gap-3 border-b border-border/70 px-4 py-4 sm:flex-row sm:items-start sm:justify-between dark:border-white/10">
				<div className="min-w-0">
					<h3 className="text-sm font-semibold">
						{t("personalSettings.emailSecurityTitle")}
					</h3>
					<p className="mt-1 text-xs leading-5 text-muted-foreground">
						{t("personalSettings.emailSecurityDescription")}
					</p>
				</div>
				<Badge variant="outline" className="w-fit rounded-md">
					{t(`personalSettings.emailStanding.${user.email_standing}`)}
				</Badge>
			</div>
			<div className="grid gap-4 px-4 py-4">
				<DetailRow
					label={t("personalSettings.currentEmail")}
					value={<span className="block min-w-0 truncate">{user.email}</span>}
				/>
				{canVerifyCurrent ? (
					<div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
						<p className="text-xs leading-5 text-muted-foreground">
							{t("personalSettings.emailVerifyCurrentHint")}
						</p>
						<Button
							type="button"
							variant="outline"
							size="sm"
							className="shrink-0"
							disabled={verifying}
							onClick={() => void verifyCurrent()}
						>
							<Icon
								name={verifying ? "Spinner" : "EnvelopeSimple"}
								className={cn("mr-2 size-4", verifying && "animate-spin")}
							/>
							{t("personalSettings.emailVerifyCurrent")}
						</Button>
					</div>
				) : null}
				{mailLinksAvailable ? (
					<form className="grid gap-3" onSubmit={submit}>
						<div className="grid gap-2">
							<label
								htmlFor="new-email"
								className="text-xs font-medium text-muted-foreground"
							>
								{t("personalSettings.newEmail")}
							</label>
							<div className="flex flex-col gap-2 sm:flex-row">
								<Input
									id="new-email"
									type="email"
									value={newEmail}
									onChange={(event) => {
										const value = event.currentTarget.value;
										setNewEmail(value);
										if (error) {
											const next = emailSchema.safeParse(value);
											setError(
												next.success
													? null
													: (next.error.issues[0]?.message ?? ""),
											);
										}
									}}
									autoComplete="email"
									placeholder={t("personalSettings.newEmailPlaceholder")}
									aria-invalid={Boolean(error)}
									aria-describedby={error ? "new-email-error" : undefined}
								/>
								<Button type="submit" disabled={submitting || !canSubmit}>
									<Icon
										name={submitting ? "Spinner" : "EnvelopeSimple"}
										className={cn("mr-2 size-4", submitting && "animate-spin")}
									/>
									{t("personalSettings.emailChangeSubmit")}
								</Button>
							</div>
							{error ? (
								<p
									id="new-email-error"
									className="text-xs leading-5 text-destructive"
								>
									{t(error)}
								</p>
							) : null}
						</div>
					</form>
				) : (
					<p role="note" className="text-sm leading-6 text-muted-foreground">
						{t("personalSettings.emailChangeUnavailable")}
					</p>
				)}
				{pending ? (
					<div className="flex flex-col gap-2 rounded-md border border-border/60 bg-muted/18 p-3 sm:flex-row sm:items-center sm:justify-between dark:border-white/10 dark:bg-muted/10">
						<div className="text-sm leading-6 text-muted-foreground">
							{sentTo === null
								? t("personalSettings.emailChangeAwaitingHint")
								: sentTo === user.email
									? t("personalSettings.emailVerifyPendingHint", {
											email: sentTo,
										})
									: t("personalSettings.emailChangePendingHint", {
											email: sentTo,
										})}
						</div>
						<div className="flex shrink-0 gap-2">
							{mailLinksAvailable ? (
								<RefreshButton
									loading={resending}
									onClick={() => void resend()}
								>
									{t("personalSettings.emailChangeResend")}
								</RefreshButton>
							) : null}
							<Button
								type="button"
								variant="outline"
								size="sm"
								disabled={cancelling}
								onClick={() => void cancel()}
							>
								<Icon
									name={cancelling ? "Spinner" : "X"}
									className={cn("mr-2 size-4", cancelling && "animate-spin")}
								/>
								{t("personalSettings.emailChangeCancel")}
							</Button>
						</div>
					</div>
				) : null}
			</div>
		</div>
	);
}
