import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { AuthUserMenu } from "@/components/common/AuthUserMenu";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";
import { loginPathWithReturn } from "@/router/routePaths";
import type { AuthUserInfo } from "@/types/api";

type Props = {
	isAuthenticated: boolean;
	user?: AuthUserInfo | null;
	onLogout: () => void;
};

export function PublicTextureHeaderActions({
	isAuthenticated,
	user,
	onLogout,
}: Props) {
	const { t } = useTranslation();
	const location = useLocation();

	if (!isAuthenticated || !user) {
		return (
			<Link
				to={loginPathWithReturn(`${location.pathname}${location.search}`)}
				aria-label={t("home.loginRegister")}
				data-theme-surface="control"
				className={cn(
					buttonVariants({ variant: "default", size: "sm" }),
					"h-10 rounded-full px-3 sm:px-4",
				)}
			>
				<Icon name="SignIn" className="size-4" />
				<span className="hidden sm:inline">{t("home.loginRegister")}</span>
			</Link>
		);
	}

	return <AuthUserMenu user={user} scope="public" onLogout={onLogout} />;
}
