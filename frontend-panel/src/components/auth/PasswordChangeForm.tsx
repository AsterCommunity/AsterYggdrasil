import { type FormEvent, useReducer, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AuthPasswordField } from "@/components/auth/AuthFormPrimitives";
import { PasswordStrengthMeter } from "@/components/auth/PasswordStrengthMeter";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { getPasswordScore, passwordStrengthKey } from "@/lib/passwordStrength";
import { cn } from "@/lib/utils";
import { firstPasswordSchema, passwordChangeSchema } from "@/lib/validation";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";

type PasswordChangeValues = {
	confirmPassword: string;
	currentPassword: string;
	newPassword: string;
};

/** Whether the form asks for the current password or sets a first one (no current). */
export type PasswordChangeMode = "change" | "first";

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

function parses(mode: PasswordChangeMode, values: PasswordChangeValues) {
	if (mode === "first") {
		return firstPasswordSchema.safeParse({
			newPassword: values.newPassword,
			confirmPassword: values.confirmPassword,
		});
	}
	return passwordChangeSchema.safeParse(values);
}

function fieldErrors(
	mode: PasswordChangeMode,
	values: PasswordChangeValues,
	touched: PasswordChangeTouched,
): PasswordChangeErrors {
	const result = parses(mode, values);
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
	mode: PasswordChangeMode,
): PasswordChangeState {
	switch (action.type) {
		case "field": {
			const values = { ...state.values, [action.field]: action.value };
			const touched = { ...state.touched, [action.field]: true };
			return {
				...state,
				values,
				touched,
				errors: fieldErrors(mode, values, touched),
			};
		}
		case "touchAll":
			return {
				...state,
				touched: allTouched,
				errors: fieldErrors(mode, state.values, allTouched),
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
		case "auth.current_password_required":
			return {
				field: "currentPassword",
				message: "passwordChange.currentPasswordRequired",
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
	mode = "change",
	onChanged,
}: {
	idPrefix: string;
	submitLabel: string;
	submitClassName?: string;
	/** `first` sets a first password on an account that has none: no current password. */
	mode?: PasswordChangeMode;
	onChanged: () => void;
}) {
	const { t } = useTranslation();
	const changePassword = useAuthStore((state) => state.changePassword);
	const refreshUser = useAuthStore((state) => state.refreshUser);
	const [state, dispatch] = useReducer(
		(current, action) => reducer(current, action, mode),
		initialState,
	);
	const { errors, showPasswords, submitting, values } = state;
	const submitGuard = useRef(false);
	const canSubmit = parses(mode, values).success;
	const passwordScore = getPasswordScore(values.newPassword);

	function update(field: Field, value: string) {
		dispatch({ type: "field", field, value });
	}

	async function submit(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const validation = parses(mode, values);
		dispatch({ type: "touchAll" });
		if (!validation.success) {
			toast.error(t("login.validationFailed"));
			return;
		}
		// The `submitting` state only disables the button after a render; a
		// second submit in the same tick must not send the request again.
		if (submitGuard.current) return;
		submitGuard.current = true;

		dispatch({ type: "submitting", value: true });
		try {
			// With a current password it is the whole proof: no recent sign-in is asked for. A
			// first password is proven by the recent sign-in instead. Ygg does not turn on MFA;
			// with it, a typed refusal would drive a verification code input here.
			await changePassword(
				mode === "first" ? undefined : values.currentPassword,
				values.newPassword,
			);
			dispatch({ type: "reset" });
			onChanged();
		} catch (error) {
			// In first-password mode there is no current-password field to point at: the account
			// got a password meanwhile (another tab), so show the refusal and refresh the user,
			// which switches the form to the change mode.
			if (
				mode === "first" &&
				error instanceof ApiError &&
				error.code === "auth.current_password_required"
			) {
				handleApiError(error);
				await refreshUser().catch(() => undefined);
				return;
			}
			const refused = refusedField(error);
			if (refused) dispatch({ type: "refused", ...refused });
			else handleApiError(error);
		} finally {
			submitGuard.current = false;
			dispatch({ type: "submitting", value: false });
		}
	}

	return (
		<form className="space-y-4" onSubmit={submit}>
			{mode === "first" ? null : (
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
			)}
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
	);
}
