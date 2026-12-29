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
		<section className="grid gap-4">
			<div className="min-w-0">
				<h3 className="text-base font-semibold text-foreground">
					{t("personalSettings.passwordChangeTitle")}
				</h3>
				<p className="mt-1 text-sm leading-6 text-muted-foreground">
					{t(
						hasPassword
							? "personalSettings.passwordChangeDescription"
							: "personalSettings.passwordSetDescription",
					)}
				</p>
			</div>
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
		</section>
	);
}
