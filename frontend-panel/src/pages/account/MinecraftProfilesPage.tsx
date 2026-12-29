import { useMinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import { AppPageShell } from "@/components/layout/AppPageShell";
import {
	ProfileDeleteDialog,
	ProfileRenameDialog,
	ProfileTextureDialogs,
} from "@/pages/account/minecraft-profiles-page/profileDialogs";
import {
	ProfileListSection,
	ProfilesPageHeader,
} from "@/pages/account/minecraft-profiles-page/profileListSection";
import { ProfilePreviewPanel } from "@/pages/account/minecraft-profiles-page/profilePreviewPanel";

/**
 * Player identities page shell: the collection on the left, the selected
 * identity's stage, details and danger zone on the right. State lives in
 * `useMinecraftProfilesPageController`; this file only assembles sections.
 */
export default function MinecraftProfilesPage() {
	const controller = useMinecraftProfilesPageController();

	return (
		<AppPageShell>
			<ProfilesPageHeader />
			<div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1.05fr)_minmax(0,1fr)]">
				<ProfileListSection controller={controller} />
				<ProfilePreviewPanel controller={controller} />
			</div>
			<ProfileTextureDialogs controller={controller} />
			<ProfileRenameDialog controller={controller} />
			<ProfileDeleteDialog controller={controller} />
		</AppPageShell>
	);
}
