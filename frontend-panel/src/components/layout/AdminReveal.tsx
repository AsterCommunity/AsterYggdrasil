import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

const DELAY_CLASS = {
	none: undefined,
	75: "delay-75",
	150: "delay-150",
	200: "delay-200",
	300: "delay-300",
} as const;

export type AdminRevealDelay = keyof typeof DELAY_CLASS;

const REVEAL_CLASS =
	"animate-in fade-in slide-in-from-top-1 duration-200 fill-mode-backwards motion-reduce:animate-none";

/**
 * Drive-style admin entrance animation (fade + slide from top, 200ms with
 * backwards fill and reduced-motion opt-out). Use delays 75/150/200 for
 * staggered detail cards instead of repeating the utility chain everywhere.
 * The CSS animation runs on mount, so pages that refresh or save in place
 * must keep the revealed subtree mounted instead of swapping it for a
 * loading branch.
 */
export function AdminReveal({
	as: Tag = "div",
	children,
	className,
	delay = "none",
}: {
	as?: "div" | "section" | "aside" | "form" | "fieldset";
	children: ReactNode;
	className?: string;
	delay?: AdminRevealDelay;
}) {
	return (
		<Tag className={cn(REVEAL_CLASS, DELAY_CLASS[delay], className)}>
			{children}
		</Tag>
	);
}
