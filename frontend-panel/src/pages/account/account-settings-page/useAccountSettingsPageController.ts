import { useCallback, useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { accountPaths } from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";

export type AccountSettingsTab =
	"profile" | "security" | "sessions" | "passkeys" | "external-auth";

const SETTINGS_TABS: readonly AccountSettingsTab[] = [
	"profile",
	"security",
	"sessions",
	"passkeys",
	"external-auth",
];

function resolveSettingsTab(location: {
	hash: string;
	pathname: string;
}): AccountSettingsTab {
	if (location.pathname === accountPaths.settingsSecurityCompat) {
		return "security";
	}
	const hash = location.hash.replace(/^#/, "");
	if (SETTINGS_TABS.includes(hash as AccountSettingsTab)) {
		return hash as AccountSettingsTab;
	}
	return "profile";
}

export function useAccountSettingsPageController() {
	const user = useAuthStore((state) => state.user);
	const location = useLocation();
	const navigate = useNavigate();
	const [activeTab, setActiveTab] = useState<AccountSettingsTab>(() =>
		resolveSettingsTab(location),
	);

	// Hash links while the page is already mounted (help page / anchor from
	// another route) still have to land on the matching tab.
	// biome-ignore lint/correctness/useExhaustiveDependencies: only external hash changes should re-sync the local tab
	useEffect(() => {
		setActiveTab(resolveSettingsTab(location));
	}, [location.pathname, location.hash]);

	const selectTab = useCallback(
		(tab: AccountSettingsTab) => {
			setActiveTab(tab);
			void navigate(
				{
					pathname: accountPaths.settings,
					hash: tab === "profile" ? "" : `#${tab}`,
				},
				{ replace: false },
			);
		},
		[navigate],
	);

	return {
		activeTab,
		setActiveTab: selectTab,
		user,
	};
}
