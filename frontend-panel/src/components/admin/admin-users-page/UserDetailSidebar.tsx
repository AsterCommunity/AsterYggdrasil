import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DateTimeText } from "@/components/common/DateTimeText";
import { UserAvatarImage } from "@/components/common/UserAvatarImage";
import { AdminReveal } from "@/components/layout/AdminReveal";
import { getNormalizedDisplayName, getUserDisplayName } from "@/lib/user";
import { cn } from "@/lib/utils";
import type { AdminUserInfo } from "@/types/api";
import { EmailStandingBadge, RoleBadge, StatusBadge } from "./UsersTable";

export function UserDetailSidebar({ user }: { user: AdminUserInfo }) {
	const { t } = useTranslation();
	const displayName = getUserDisplayName(user);
	const showUsernameSecondary =
		getNormalizedDisplayName(user.profile.display_name) != null &&
		displayName !== user.username;
	return (
		<AdminReveal
			as="aside"
			className="rounded-xl bg-muted/30 p-4 lg:sticky lg:top-6 lg:self-start"
		>
			<div className="space-y-5">
				<div className="flex flex-col gap-y-3 max-lg:flex-row max-lg:items-start max-lg:gap-3">
					<UserAvatarImage
						name={displayName}
						avatar={user.profile.avatar}
						size="xl"
						className="size-40 rounded-full text-4xl max-lg:size-16 max-lg:text-xl"
					/>
					<div className="space-y-3 max-lg:min-w-0 max-lg:flex-1">
						<div className="space-y-1">
							<h3 className="break-words text-lg font-semibold text-foreground">
								{displayName}
							</h3>
							{showUsernameSecondary ? (
								<p className="text-sm text-muted-foreground">
									@{user.username}
								</p>
							) : null}
							<p className="break-all text-sm text-muted-foreground">
								{user.email}
							</p>
						</div>
						<div className="flex flex-wrap gap-2">
							<RoleBadge userRole={user.role} />
							<StatusBadge status={user.status} />
						</div>
					</div>
				</div>

				<div className="grid gap-3 border-t pt-5 sm:grid-cols-2 lg:grid-cols-1">
					<SidebarMetric label="ID" value={String(user.id)} mono />
					<SidebarMetric
						label={t("admin.users.groupLabel")}
						value={user.group_name}
					/>
					<SidebarMetric
						label={t("admin.users.profileCountLabel")}
						value={String(user.profile_count)}
					/>
					<SidebarMetric
						label={t("admin.users.emailStandingLabel")}
						value={<EmailStandingBadge standing={user.email_standing} />}
					/>
					{user.email_verified_at != null && (
						<SidebarMetric
							label={t("admin.users.emailVerifiedAt")}
							value={<DateTimeText value={user.email_verified_at} />}
						/>
					)}
					<SidebarMetric
						label={t("admin.users.createdAt")}
						value={<DateTimeText value={user.created_at} />}
					/>
					<SidebarMetric
						label={t("admin.users.updatedAt")}
						value={<DateTimeText value={user.updated_at} />}
					/>
				</div>
			</div>
		</AdminReveal>
	);
}

function SidebarMetric({
	label,
	mono,
	value,
}: {
	label: string;
	mono?: boolean;
	value: ReactNode;
}) {
	return (
		<div className="space-y-1 rounded-lg bg-secondary/40 p-3">
			<p className="text-muted-foreground text-xs uppercase">{label}</p>
			<p
				className={cn(
					"break-words text-foreground text-sm",
					mono && "font-mono",
				)}
			>
				{value}
			</p>
		</div>
	);
}
