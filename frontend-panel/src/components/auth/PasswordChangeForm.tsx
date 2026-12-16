import { type FormEvent, useReducer } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AuthPasswordField } from "@/components/auth/AuthFormPrimitives";
import { PasswordStrengthMeter } from "@/components/auth/PasswordStrengthMeter";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { useRecentSignIn } from "@/hooks/useRecentSignIn";
import { getPasswordScore, passwordStrengthKey } from "@/lib/passwordStrength";
import { cn } from "@/lib/utils";
import { passwordChangeSchema } from "@/lib/validation";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";

type PasswordChangeValues = {
	confirmPassword: string;
	currentPassword: string;
	newPassword: string;
};

type Field = keyof PasswordChangeValues;
type PasswordChangeTouched = Record<Field, boolean>;
type PasswordChangeErrors = Partial<Record<Field, string>>;

const FIELDS = ["currentPassword", "newPassword", "confirmPassword"] as const;

const initialValues: PasswordChangeValues = {
	confirmPassword: "",
	currentPassword: "",
	newPassword: "",
};

const untouched: PasswordChangeTouched = {
	confirmPassword: false,
	currentPassword: false,
	newPassword: false,
};

const allTouched: PasswordChangeTouched = {
	confirmPassword: true,
	currentPassword: true,
	newPassword: true,
};

type PasswordChangeState = {
	errors: PasswordChangeErrors;
	showPasswords: boolean;
	submitting: boolean;
	touched: PasswordChangeTouched;
	values: PasswordChangeValues;
};

type PasswordChangeAction =
	| { type: "field"; field: Field; value: string }
	| { type: "touchAll" }
	| { type: "togglePasswords" }
	| { type: "submitting"; value: boolean }
	| { type: "refused"; field: Field; message: string }
	| { type: "reset" };

const initialState: PasswordChangeState = {
	errors: {},
	showPasswords: false,
	submitting: false,
	touched: untouched,
	values: initialValues,
};

function fieldErrors(
	values: PasswordChangeValues,
	touched: PasswordChangeTouched,
): PasswordChangeErrors {
	const result = passwordChangeSchema.safeParse(values);
	if (result.success) return {};

	const next: PasswordChangeErrors = {};
	for (const issue of result.error.issues) {
		const field = FIELDS.find((name) => name === issue.path[0]);
		if (field && touched[field]) next[field] ??= issue.message;
	}
	return next;
}

function reducer(
	state: PasswordChangeState,
	action: PasswordChangeAction,
): PasswordChangeState {
	switch (action.type) {
		case "field": {
			const values = { ...state.values, [action.field]: action.value };
			const touched = { ...state.touched, [action.field]: true };
			return {
				...state,
				values,
				touched,
				errors: fieldErrors(values, touched),
			};
		}
		case "touchAll":
			return {
				...state,
				touched: allTouched,
				errors: fieldErrors(state.values, allTouched),
			};
		case "togglePasswords":
			return { ...state, showPasswords: !state.showPasswords };
		case "submitting":
			return { ...state, submitting: action.value };
		case "refused":
			return {
				...state,
				errors: { ...state.errors, [action.field]: action.message },
			};
		case "reset":
			return { ...initialState, showPasswords: state.showPasswords };
	}
}

/** The field a refused change points at, from the server's error code. */
function refusedField(
	error: unknown,
): { field: Field; message: string } | null {
	if (!(error instanceof ApiError)) return null;
	switch (error.code) {
		case "auth.credentials_failed":
			return {
				field: "currentPassword",
				message: "passwordChange.currentPasswordIncorrect",
			};
		case "auth.password_policy_failed":
			return {
				field: "newPassword",
				message: "passwordChange.newPasswordRejected",
			};
		default:
			return null;
	}
}

/**
 * Changing one's own password: the current password, a new one and its
 * confirmation, checked as typed against the server's password floor. The
 * server keeps this session and ends every other one; `onChanged` runs after
 * it did, with the form already cleared.
 */
export function PasswordChangeForm({
	idPrefix,
	submitLabel,
	submitClassName,
	onChanged,
}: {
	idPrefix: string;
	submitLabel: string;
	submitClassName?: string;
	onChanged: () => void;
}) {
	const { t } = useTranslation();
	const changePassword = useAuthStore((state) => state.changePassword);
	const [state, dispatch] = useReducer(reducer, initialState);
	const { withRecentSignIn, reverifyDialog } = useRecentSignIn();
	const { errors, showPasswords, submitting, values } = state;
	const canSubmit = passwordChangeSchema.safeParse(values).success;
	const passwordScore = getPasswordScore(values.newPassword);

	function update(field: Field, value: string) {
		dispatch({ type: "field", field, value });
	}

	async function submit(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const validation = passwordChangeSchema.safeParse(values);
		dispatch({ type: "touchAll" });
		if (!validation.success) {
			toast.error(t("login.validationFailed"));
			return;
		}

		dispatch({ type: "submitting", value: true });
		try {
			// TODO(AsterForge#861): drop the reverify fallback once the password change proves
			// recency itself. #861 also answers a typed refusal for accounts with TOTP; the
			// verification code input it drives belongs here and changes together with this.
			const outcome = await withRecentSignIn(() =>
				changePassword(
					validation.data.currentPassword,
					validation.data.newPassword,
				),
			);
			if (outcome.status === "cancelled") return;
			dispatch({ type: "reset" });
			onChanged();
		} catch (error) {
			const refused = refusedField(error);
			if (refused) dispatch({ type: "refused", ...refused });
			else handleApiError(error);
		} finally {
			dispatch({ type: "submitting", value: false });
		}
	}

	// The dialog stays outside the form: React bubbles its own submit through the portal.
	return (
		<>
			{reverifyDialog}
			<form className="space-y-4" onSubmit={submit}>
				<AuthPasswordField
					id={`${idPrefix}-current-password`}
					label={t("login.currentPassword")}
					value={values.currentPassword}
					error={errors.currentPassword && t(errors.currentPassword)}
					autoComplete="current-password"
					placeholder={t("login.passwordPlaceholder")}
					showPassword={showPasswords}
					onChange={(value) => update("currentPassword", value)}
					onToggleShowPassword={() => dispatch({ type: "togglePasswords" })}
				/>
				<AuthPasswordField
					id={`${idPrefix}-new-password`}
					label={t("login.newPassword")}
					value={values.newPassword}
					error={errors.newPassword && t(errors.newPassword)}
					autoComplete="new-password"
					placeholder={t("login.passwordPlaceholder")}
					maxLength={128}
					showPassword={showPasswords}
					onChange={(value) => update("newPassword", value)}
				/>
				<AuthPasswordField
					id={`${idPrefix}-confirm-password`}
					label={t("login.confirmPassword")}
					value={values.confirmPassword}
					error={errors.confirmPassword && t(errors.confirmPassword)}
					autoComplete="new-password"
					placeholder={t("login.confirmPasswordPlaceholder")}
					maxLength={128}
					showPassword={showPasswords}
					onChange={(value) => update("confirmPassword", value)}
				/>
				<PasswordStrengthMeter
					label={t("login.passwordStrength")}
					value={t(passwordStrengthKey(passwordScore))}
					score={passwordScore}
				/>
				<div className="pt-1">
					<Button
						type="submit"
						className={submitClassName}
						disabled={submitting || !canSubmit}
					>
						<Icon
							name={submitting ? "Spinner" : "Key"}
							className={cn("size-4", submitting && "animate-spin")}
						/>
						{submitLabel}
					</Button>
				</div>
			</form>
		</>
	);
}
