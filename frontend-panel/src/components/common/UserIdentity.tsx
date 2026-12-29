import { UserAvatarImage } from "@/components/common/UserAvatarImage";
import { cn } from "@/lib/utils";
import type { AvatarInfo } from "@/types/api";

/**
 * Shared admin user display: avatar, display name, and a muted secondary line
 * with `@username` (when it differs from the display name) and `#id`.
 * Mirrors Drive's UserIdentity and replaces the copy-pasted uploader cell.
 */
export function UserIdentity({
	avatar,
	avatarClassName,
	className,
	fallbackLabel = "-",
	id,
	name,
	showId = true,
	showUsername = true,
	size = "sm",
	username,
}: {
	avatar?: AvatarInfo | null;
	avatarClassName?: string;
	className?: string;
	fallbackLabel?: string;
	id?: number | string | null;
	name?: string | null;
	showId?: boolean;
	showUsername?: boolean;
	size?: "sm" | "md";
	username?: string | null;
}) {
	const displayName = name?.trim() || username?.trim() || "";
	if (!displayName) {
		return (
			<span className={cn("text-sm text-muted-foreground", className)}>
				{fallbackLabel}
			</span>
		);
	}
	const usernameText = username?.trim();
	const secondaryParts: string[] = [];
	if (showUsername && usernameText && usernameText !== displayName) {
		secondaryParts.push(`@${usernameText}`);
	}
	if (showId && id != null) {
		secondaryParts.push(`#${id}`);
	}

	return (
		<div className={cn("flex min-w-0 items-center gap-2.5", className)}>
			<UserAvatarImage
				avatar={avatar}
				name={displayName}
				alt=""
				size={size}
				className={cn("rounded-full", avatarClassName)}
			/>
			<div className="min-w-0">
				<div className="truncate text-sm font-medium text-foreground">
					{displayName}
				</div>
				{secondaryParts.length > 0 ? (
					<div className="mt-0.5 truncate text-xs text-muted-foreground">
						{secondaryParts.join(" · ")}
					</div>
				) : null}
			</div>
		</div>
	);
}
