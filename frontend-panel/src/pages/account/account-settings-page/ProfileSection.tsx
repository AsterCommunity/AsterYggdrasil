import { type ChangeEvent, useReducer, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
	SettingsRow,
	SettingsSection,
} from "@/components/common/SettingsScaffold";
import { UserAvatarImage } from "@/components/common/UserAvatarImage";
import { AvatarCropDialog } from "@/components/settings/AvatarCropDialog";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { handleApiError } from "@/hooks/useApiError";
import { useAuthStore } from "@/stores/authStore";
import type { AuthUserInfo, AvatarSource } from "@/types/api";

type ProfileSectionState = {
	cropOpen: boolean;
	displayName: string;
	savingAvatar: boolean;
	savingProfile: boolean;
	selectedFile: File | null;
};

type ProfileSectionAction =
	| { type: "avatar_file_selected"; file: File }
	| { type: "close_crop" }
	| { type: "set_crop_open"; value: boolean }
	| { type: "set_display_name"; value: string }
	| { type: "set_saving_avatar"; value: boolean }
	| { type: "set_saving_profile"; value: boolean };

function profileSectionReducer(
	state: ProfileSectionState,
	action: ProfileSectionAction,
): ProfileSectionState {
	switch (action.type) {
		case "avatar_file_selected":
			return { ...state, cropOpen: true, selectedFile: action.file };
		case "close_crop":
			return { ...state, cropOpen: false, selectedFile: null };
		case "set_crop_open":
			return { ...state, cropOpen: action.value };
		case "set_display_name":
			return { ...state, displayName: action.value };
		case "set_saving_avatar":
			return { ...state, savingAvatar: action.value };
		case "set_saving_profile":
			return { ...state, savingProfile: action.value };
	}
}

export function ProfileSection({ user }: { user: AuthUserInfo }) {
	const { t } = useTranslation();
	const updateProfile = useAuthStore((state) => state.updateProfile);
	const updateAvatarSource = useAuthStore((state) => state.setAvatarSource);
	const updateAvatarFile = useAuthStore((state) => state.uploadAvatar);
	const fileInputRef = useRef<HTMLInputElement | null>(null);
	const [state, dispatch] = useReducer(profileSectionReducer, {
		cropOpen: false,
		displayName: user.profile?.display_name ?? "",
		savingAvatar: false,
		savingProfile: false,
		selectedFile: null,
	} satisfies ProfileSectionState);
	const { cropOpen, displayName, savingAvatar, savingProfile, selectedFile } =
		state;
	const profileName = user.profile?.display_name?.trim() || user.username;
	const avatarSource = user.profile?.avatar.source ?? "none";
	const profileDirty = displayName !== (user.profile?.display_name ?? "");
	const actionBusy = savingProfile || savingAvatar;

	const handleAvatarFileChange = (event: ChangeEvent<HTMLInputElement>) => {
		const file = event.currentTarget.files?.[0] ?? null;
		event.currentTarget.value = "";
		if (!file) return;
		dispatch({ type: "avatar_file_selected", file });
	};

	const saveProfile = async () => {
		dispatch({ type: "set_saving_profile", value: true });
		try {
			await updateProfile({
				display_name: displayName.trim() || null,
			});
			toast.success(t("personalSettings.profileUpdated"));
		} catch (error) {
			handleApiError(error);
		} finally {
			dispatch({ type: "set_saving_profile", value: false });
		}
	};

	const uploadAvatar = async (file: File) => {
		dispatch({ type: "set_saving_avatar", value: true });
		try {
			await updateAvatarFile(file);
			toast.success(t("personalSettings.avatarUpdated"));
			return true;
		} catch (error) {
			handleApiError(error);
			return false;
		} finally {
			dispatch({ type: "set_saving_avatar", value: false });
		}
	};

	const setAvatarSource = async (source: Exclude<AvatarSource, "upload">) => {
		dispatch({ type: "set_saving_avatar", value: true });
		try {
			await updateAvatarSource({ source });
			toast.success(t("personalSettings.avatarSourceUpdated"));
		} catch (error) {
			handleApiError(error);
		} finally {
			dispatch({ type: "set_saving_avatar", value: false });
		}
	};

	return (
		<SettingsSection
			title={t("personalSettings.sections.profile")}
			description={t("personalSettings.sectionDescriptions.profile")}
			contentClassName="pt-0"
		>
			<form className="divide-y divide-border/70">
				<div className="flex min-w-0 items-center gap-4 py-5">
					<UserAvatarImage
						name={profileName}
						avatar={user.profile?.avatar}
						size="xl"
						className="size-20 shrink-0 ring-1 ring-border/35 sm:size-24"
					/>
					<div className="min-w-0 space-y-1">
						<p className="truncate text-base font-semibold text-foreground">
							{profileName}
						</p>
						<p className="truncate text-sm text-muted-foreground">
							@{user.username}
						</p>
						{user.email ? (
							<p className="truncate text-sm text-muted-foreground">
								{user.email}
							</p>
						) : null}
						<p className="truncate text-xs text-muted-foreground/80">
							{t(`personalSettings.avatarSource_${avatarSource}`)}
						</p>
					</div>
				</div>

				<SettingsRow
					label={t("personalSettings.avatarTitle")}
					description={t("personalSettings.avatarDescription")}
					className="py-5"
					controlClassName="md:max-w-[460px]"
				>
					<input
						ref={fileInputRef}
						type="file"
						accept="image/png,image/jpeg,image/webp"
						aria-label={t("personalSettings.avatarUpload")}
						className="hidden"
						onChange={handleAvatarFileChange}
					/>
					<div className="grid gap-2 sm:grid-cols-2">
						<Button
							type="button"
							size="sm"
							disabled={actionBusy}
							onClick={() => fileInputRef.current?.click()}
						>
							<Icon name="Upload" className="mr-2 size-4" />
							{t("personalSettings.avatarUpload")}
						</Button>
						<Button
							type="button"
							size="sm"
							variant="outline"
							disabled={actionBusy || avatarSource === "gravatar"}
							onClick={() => void setAvatarSource("gravatar")}
						>
							<Icon name="EnvelopeSimple" className="mr-2 size-4" />
							{t("personalSettings.avatarUseGravatar")}
						</Button>
						<Button
							type="button"
							size="sm"
							variant="ghost"
							disabled={actionBusy || avatarSource === "none"}
							onClick={() => void setAvatarSource("none")}
							className="justify-start text-muted-foreground hover:text-destructive sm:col-span-2"
						>
							<Icon name="Trash" className="mr-2 size-4" />
							{t("personalSettings.avatarRemove")}
						</Button>
					</div>
				</SettingsRow>

				<SettingsRow
					label={t("personalSettings.displayName")}
					description={t("personalSettings.displayNameDescription")}
					className="py-5"
					controlClassName="md:max-w-[460px]"
				>
					<div className="flex flex-col gap-2 sm:flex-row">
						<Input
							id="display-name"
							aria-label={t("personalSettings.displayName")}
							value={displayName}
							maxLength={64}
							placeholder={t("personalSettings.displayNamePlaceholder")}
							disabled={actionBusy}
							onChange={(event) =>
								dispatch({
									type: "set_display_name",
									value: event.currentTarget.value,
								})
							}
						/>
						<Button
							type="button"
							disabled={!profileDirty || actionBusy}
							onClick={() => void saveProfile()}
							className="shrink-0"
						>
							{savingProfile ? (
								<Icon name="Spinner" className="mr-2 size-4 animate-spin" />
							) : null}
							{t("common.save")}
						</Button>
					</div>
				</SettingsRow>
			</form>

			<AvatarCropDialog
				open={cropOpen}
				file={selectedFile}
				busy={savingAvatar}
				onOpenChange={(open) => {
					dispatch(
						open
							? { type: "set_crop_open", value: true }
							: { type: "close_crop" },
					);
				}}
				onConfirm={uploadAvatar}
			/>
		</SettingsSection>
	);
}
