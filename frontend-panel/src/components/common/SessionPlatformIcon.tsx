import type { ComponentType } from "react";
import {
	FaAndroid,
	FaApple,
	FaChrome,
	FaDisplay,
	FaEdge,
	FaFirefoxBrowser,
	FaLinux,
	FaMobileScreenButton,
	FaOpera,
	FaSafari,
	FaTabletScreenButton,
	FaWindows,
} from "react-icons/fa6";
import { PiBrowsers, PiDesktop, PiGlobeHemisphereWest } from "react-icons/pi";
import {
	parseUserAgent,
	type UserAgentBrowserFamily,
	type UserAgentDeviceType,
	type UserAgentOsFamily,
} from "@/lib/userAgent";
import { cn } from "@/lib/utils";

type SessionIconComponent = ComponentType<{ className?: string }>;

interface SessionIconPresentation {
	className: string;
	Icon: SessionIconComponent;
}

const GENERIC_BROWSER_PRESENTATION: SessionIconPresentation = {
	className: "text-primary",
	Icon: PiGlobeHemisphereWest,
};

const APPLE_PLATFORM_PRESENTATION: SessionIconPresentation = {
	className: "text-muted-foreground",
	Icon: FaApple,
};

const BROWSER_PRESENTATIONS: Partial<
	Record<UserAgentBrowserFamily, SessionIconPresentation>
> = {
	chrome: {
		className: "text-primary",
		Icon: FaChrome,
	},
	edge: {
		className: "text-primary",
		Icon: FaEdge,
	},
	firefox: {
		className: "text-primary",
		Icon: FaFirefoxBrowser,
	},
	opera: {
		className: "text-primary",
		Icon: FaOpera,
	},
	safari: {
		className: "text-primary",
		Icon: FaSafari,
	},
	"samsung-internet": {
		className: "text-primary",
		Icon: PiBrowsers,
	},
};

const DEVICE_FALLBACK_PRESENTATIONS: Record<
	UserAgentDeviceType,
	SessionIconPresentation
> = {
	desktop: {
		className: "text-muted-foreground",
		Icon: PiDesktop,
	},
	mobile: {
		className: "text-muted-foreground",
		Icon: FaMobileScreenButton,
	},
	tablet: {
		className: "text-muted-foreground",
		Icon: FaTabletScreenButton,
	},
	unknown: {
		className: "text-muted-foreground",
		Icon: FaDisplay,
	},
};

const PLATFORM_PRESENTATIONS: Partial<
	Record<UserAgentOsFamily, SessionIconPresentation>
> = {
	android: {
		className: "text-muted-foreground",
		Icon: FaAndroid,
	},
	chromeos: {
		className: "text-primary",
		Icon: FaChrome,
	},
	ios: APPLE_PLATFORM_PRESENTATION,
	ipados: APPLE_PLATFORM_PRESENTATION,
	linux: {
		className: "text-muted-foreground",
		Icon: FaLinux,
	},
	macos: APPLE_PLATFORM_PRESENTATION,
	windows: {
		className: "text-muted-foreground",
		Icon: FaWindows,
	},
};

function getBrowserPresentation(
	browserFamily: UserAgentBrowserFamily,
): SessionIconPresentation {
	return BROWSER_PRESENTATIONS[browserFamily] ?? GENERIC_BROWSER_PRESENTATION;
}

function getDeviceFallbackPresentation(
	deviceType: UserAgentDeviceType,
): SessionIconPresentation {
	return DEVICE_FALLBACK_PRESENTATIONS[deviceType];
}

function getPlatformPresentation(
	osFamily: UserAgentOsFamily,
	deviceType: UserAgentDeviceType,
): SessionIconPresentation {
	return (
		PLATFORM_PRESENTATIONS[osFamily] ??
		getDeviceFallbackPresentation(deviceType)
	);
}

export function SessionPlatformIcon({
	className,
	userAgent,
}: {
	className?: string;
	userAgent?: string | null;
}) {
	const parsed = parseUserAgent(userAgent);
	const browser = getBrowserPresentation(parsed.browserFamily);
	const platform = getPlatformPresentation(parsed.osFamily, parsed.deviceType);

	return (
		<span
			className={cn(
				"relative flex size-8 shrink-0 items-center justify-center",
				className,
			)}
			aria-hidden="true"
		>
			<browser.Icon className={cn("size-4", browser.className)} />
			<span className="absolute -right-1 -bottom-1 flex size-4 items-center justify-center rounded-full border border-background bg-background shadow-sm dark:shadow-none">
				<platform.Icon className={cn("h-2.5 w-2.5", platform.className)} />
			</span>
		</span>
	);
}
