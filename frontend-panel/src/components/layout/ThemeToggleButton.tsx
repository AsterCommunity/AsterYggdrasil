import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Icon, type IconName } from "@/components/ui/icon";
import { cn } from "@/lib/utils";
import {
	THEME_MODES,
	type ThemeMode,
	useThemeStore,
} from "@/stores/themeStore";

type ThemeToggleButtonProps = {
	className?: string;
	tone?: "default" | "hero";
};

const MODE_OPTIONS: readonly {
	mode: ThemeMode;
	labelKey: string;
	icon: IconName;
}[] = [
	{ mode: THEME_MODES.light, labelKey: "shell.theme.light", icon: "Sun" },
	{ mode: THEME_MODES.dark, labelKey: "shell.theme.dark", icon: "Moon" },
	{
		mode: THEME_MODES.system,
		labelKey: "shell.theme.system",
		icon: "Monitor",
	},
];

function iconForMode(mode: ThemeMode): IconName {
	if (mode === THEME_MODES.dark) return "Moon";
	if (mode === THEME_MODES.system) return "Monitor";
	return "Sun";
}

export function ThemeToggleButton({
	className,
	tone = "default",
}: ThemeToggleButtonProps) {
	const { t } = useTranslation();
	const mode = useThemeStore((state) => state.mode);
	const setMode = useThemeStore((state) => state.setMode);

	return (
		<DropdownMenu>
			<DropdownMenuTrigger
				render={
					<Button
						type="button"
						variant="ghost"
						size="icon-sm"
						data-theme-surface="control"
						className={cn(
							"size-9 rounded-full border border-border/60 bg-card/70 text-foreground shadow-xs backdrop-blur hover:bg-card",
							tone === "hero" && "border-border/50 bg-card/64 shadow-sm",
							className,
						)}
						aria-label={t("shell.themeAction")}
						title={t("shell.themeAction")}
					/>
				}
			>
				<Icon name={iconForMode(mode)} className="size-4" />
			</DropdownMenuTrigger>
			<DropdownMenuContent
				align="end"
				className="w-44 border-border/70 bg-popover/95 p-1.5 text-popover-foreground shadow-xl shadow-black/10 backdrop-blur-xl"
			>
				{MODE_OPTIONS.map((option) => (
					<DropdownMenuItem
						key={option.mode}
						render={<button type="button" />}
						className={cn(
							"flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors hover:bg-accent focus:bg-accent",
							mode === option.mode && "bg-accent/70 font-medium",
						)}
						onClick={() => setMode(option.mode)}
					>
						<Icon name={option.icon} className="size-4 text-muted-foreground" />
						<span className="flex-1">{t(option.labelKey)}</span>
						{mode === option.mode ? (
							<Icon name="Check" className="size-4 text-primary" />
						) : null}
					</DropdownMenuItem>
				))}
			</DropdownMenuContent>
		</DropdownMenu>
	);
}
