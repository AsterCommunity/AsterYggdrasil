import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Icon, type IconName } from "@/components/ui/icon";
import { accountPaths, publicPaths } from "@/router/routePaths";

const QUICK_ACTIONS: readonly {
	id: string;
	icon: IconName;
	titleKey: string;
	descriptionKey: string;
	to: string;
	reloadDocument?: boolean;
}[] = [
	{
		id: "create",
		icon: "User",
		titleKey: "account.overview.actionCreateTitle",
		descriptionKey: "account.overview.actionCreateDescription",
		to: accountPaths.profiles,
	},
	{
		id: "upload",
		icon: "Upload",
		titleKey: "account.overview.actionUploadTitle",
		descriptionKey: "account.overview.actionUploadDescription",
		to: accountPaths.wardrobe,
	},
	{
		id: "library",
		icon: "Images",
		titleKey: "account.overview.actionLibraryTitle",
		descriptionKey: "account.overview.actionLibraryDescription",
		to: publicPaths.textureLibrary,
		reloadDocument: true,
	},
];

export function QuickActionsCard() {
	const { t } = useTranslation();

	return (
		<section
			aria-labelledby="overview-quick-title"
			className="flex min-w-0 flex-col rounded-2xl bg-card p-6"
		>
			<div className="flex items-center gap-2">
				<Icon name="Play" className="size-5 text-primary" />
				<h2
					id="overview-quick-title"
					className="text-xl font-semibold tracking-normal text-foreground"
				>
					{t("account.overview.quickTitle")}
				</h2>
			</div>

			<div className="mt-4 grid flex-1 gap-3 sm:grid-cols-3">
				{QUICK_ACTIONS.map((action) => (
					<Link
						key={action.id}
						to={action.to}
						reloadDocument={action.reloadDocument}
						className="group flex flex-col items-center justify-center gap-1.5 rounded-2xl bg-secondary/50 px-3 py-4 text-center transition-[background-color,translate] duration-200 ease-out hover:-translate-y-0.5 hover:bg-primary-soft/70 focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none motion-reduce:transition-none motion-reduce:hover:translate-y-0"
					>
						<span className="grid size-10 place-items-center rounded-xl bg-primary-soft text-primary transition-colors duration-200 ease-out group-hover:bg-primary group-hover:text-primary-foreground">
							<Icon name={action.icon} className="size-5" />
						</span>
						<span className="text-sm font-semibold text-foreground">
							{t(action.titleKey)}
						</span>
						<span className="text-xs leading-5 text-muted-foreground">
							{t(action.descriptionKey)}
						</span>
					</Link>
				))}
			</div>
		</section>
	);
}
