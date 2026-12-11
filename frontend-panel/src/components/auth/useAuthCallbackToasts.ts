import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { getApiErrorMessage } from "@/hooks/useApiError";
import {
	clearPasswordResetRedirectSearch,
	getPasswordResetRedirectState,
} from "@/lib/passwordResetRedirect";
import { type ApiClientErrorCode, ApiError } from "@/services/http";

/** The shape of an API error code the callback may carry (`external_auth.state_expired`). */
const ERROR_CODE_PATTERN = /^[a-z0-9_]+(\.[a-z0-9_]+)*$/;

/**
 * Toasts for the redirects that land on the login and register pages (a
 * finished password reset, a failed external sign-in callback with its error
 * code), then drops their query parameters from the address.
 */
export function useAuthCallbackToasts() {
	const { t } = useTranslation();
	const location = useLocation();
	const locationSearch = location.search;
	const locationPathname = location.pathname;
	const navigate = useNavigate();

	useEffect(() => {
		const passwordReset = getPasswordResetRedirectState(locationSearch);
		const searchParams = new URLSearchParams(locationSearch);
		const externalAuthStatus = searchParams.get("external_auth");
		if (!passwordReset && !externalAuthStatus) {
			return;
		}

		if (passwordReset?.status === "success") {
			toast.success(t("login.passwordResetSuccess"));
		}

		if (externalAuthStatus === "error") {
			const code = searchParams.get("code") ?? "";
			toast.error(
				ERROR_CODE_PATTERN.test(code)
					? getApiErrorMessage(
							new ApiError(
								code as ApiClientErrorCode,
								t("login.externalAuthFailed"),
							),
						)
					: t("login.externalAuthFailed"),
			);
		}

		const cleanedParams = new URLSearchParams(
			clearPasswordResetRedirectSearch(locationSearch),
		);
		cleanedParams.delete("external_auth");
		cleanedParams.delete("code");
		const cleanedSearch = cleanedParams.toString();
		navigate(
			{
				pathname: locationPathname,
				search: cleanedSearch ? `?${cleanedSearch}` : "",
			},
			{ replace: true },
		);
	}, [locationPathname, locationSearch, navigate, t]);
}
