import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";

/**
 * Cancel / save controls shared by the detail header and the bottom bar,
 * mirroring Drive's user editor: Save appears only while the draft differs
 * from the loaded account.
 */
export function UserDetailFooterActions({
	busy,
	hasProfileChanges,
	profileInvalid,
	savingProfile,
	onBack,
	onSave,
}: {
	busy: boolean;
	hasProfileChanges: boolean;
	profileInvalid: boolean;
	savingProfile: boolean;
	onBack: () => void;
	onSave: () => void;
}) {
	const { t } = useTranslation();
	return (
		<>
			<Button
				type="button"
				variant="outline"
				disabled={busy || savingProfile}
				onClick={onBack}
			>
				{t("common.cancel")}
			</Button>
			{hasProfileChanges ? (
				<Button
					type="button"
					disabled={savingProfile || profileInvalid}
					onClick={onSave}
				>
					<Icon
						name={savingProfile ? "Spinner" : "FloppyDisk"}
						className={cn("mr-2 size-4", savingProfile && "animate-spin")}
					/>
					{t("admin.users.saveChanges")}
				</Button>
			) : null}
		</>
	);
}
