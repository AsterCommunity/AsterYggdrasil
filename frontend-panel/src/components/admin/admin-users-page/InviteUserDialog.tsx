import type { FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { LoadingButton } from "@/components/common/LoadingButton";
import { Button } from "@/components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ADMIN_CONTROL_HEIGHT_CLASS } from "@/lib/constants";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type {
	AdminUserInvitationInfo,
	CreateUserInvitationRequest,
} from "@/types/api";

interface InviteUserDialogProps {
	createdInvitation: AdminUserInvitationInfo | null;
	error: string | null;
	form: CreateUserInvitationRequest;
	inviting: boolean;
	open: boolean;
	onFieldChange: (value: string) => void;
	onOpenChange: (open: boolean) => void;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}

export function InviteUserDialog({
	createdInvitation,
	error,
	form,
	inviting,
	open,
	onFieldChange,
	onOpenChange,
	onSubmit,
}: InviteUserDialogProps) {
	const { t } = useTranslation();
	// An invitation is only a mailed link: without mail delivery and a public site URL the
	// server refuses it.
	const mailLinksAvailable = useFrontendConfigStore(
		(state) => state.mailLinksAvailable,
	);
	const emailErrorId = "invite-user-email-error";

	function handleOpenChange(nextOpen: boolean) {
		if (inviting && !nextOpen) return;
		onOpenChange(nextOpen);
	}

	return (
		<Dialog open={open} onOpenChange={handleOpenChange}>
			<DialogContent keepMounted className="sm:max-w-md">
				<form onSubmit={onSubmit} autoComplete="off" className="space-y-4">
					<DialogHeader>
						<DialogTitle>{t("admin.users.inviteUser")}</DialogTitle>
						<DialogDescription>
							{t("admin.users.inviteUserDescription")}
						</DialogDescription>
					</DialogHeader>
					<div className="space-y-2">
						<Label htmlFor="invite-user-email">
							{t("admin.users.inviteEmail")}
						</Label>
						<Input
							id="invite-user-email"
							name="admin-invite-user-email"
							type="email"
							value={form.email}
							onChange={(event) => onFieldChange(event.target.value)}
							autoComplete="off"
							required
							className={ADMIN_CONTROL_HEIGHT_CLASS}
							aria-invalid={Boolean(error)}
							aria-describedby={error ? emailErrorId : undefined}
						/>
						{error ? (
							<p id={emailErrorId} className="text-xs text-destructive">
								{error}
							</p>
						) : null}
					</div>
					{mailLinksAvailable ? null : (
						<p className="text-sm text-muted-foreground">
							{t("admin.users.inviteNeedsMail")}
						</p>
					)}
					{createdInvitation ? (
						<div className="space-y-1 rounded-lg border border-border/70 bg-muted/25 p-3">
							<p className="text-sm font-medium">
								{t("admin.users.invitationCreated")}
							</p>
							<p className="text-xs text-muted-foreground">
								{t("admin.users.invitationMailed", {
									email: createdInvitation.email ?? form.email,
								})}
							</p>
						</div>
					) : null}
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							onClick={() => handleOpenChange(false)}
							disabled={inviting}
						>
							{t("common.cancel")}
						</Button>
						<LoadingButton
							type="submit"
							loading={inviting}
							icon="EnvelopeSimple"
							disabled={!mailLinksAvailable}
						>
							{t("admin.users.sendInvitation")}
						</LoadingButton>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}
