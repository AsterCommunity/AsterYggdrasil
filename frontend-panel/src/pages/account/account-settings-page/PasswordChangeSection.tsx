import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { PasswordChangeForm } from "@/components/auth/PasswordChangeForm";
import { useAuthStore } from "@/stores/authStore";

/** Changing (or, on an account without one, setting) the password from the settings page; other
 * sessions end, this one goes on. */
export function PasswordChangeSection() {
	const { t } = useTranslation();
	const hasPassword = useAuthStore((state) => state.user?.has_password ?? true);

	return (
		<div className="rounded-lg border border-border/70 bg-background/55 dark:border-white/10 dark:bg-input/10">
			<div className="border-b border-border/70 px-4 py-4 dark:border-white/10">
				<h3 className="text-sm font-semibold">
					{t("personalSettings.passwordChangeTitle")}
				</h3>
				<p className="mt-1 text-xs leading-5 text-muted-foreground">
					{t(
						hasPassword
							? "personalSettings.passwordChangeDescription"
							: "personalSettings.passwordSetDescription",
					)}
				</p>
			</div>
			<div className="px-4 py-4">
				<PasswordChangeForm
					idPrefix="settings"
					submitLabel={t(
						hasPassword
							? "personalSettings.passwordChangeSubmit"
							: "personalSettings.passwordSetSubmit",
					)}
					mode={hasPassword ? "change" : "first"}
					onChanged={() =>
						toast.success(
							t(
								hasPassword
									? "personalSettings.passwordChanged"
									: "personalSettings.passwordSet",
							),
						)
					}
				/>
			</div>
		</div>
	);
}
