import type * as React from "react";
import {
	textControlClasses,
	textControlFocusClasses,
} from "@/components/ui/textControlStyles";
import { cn } from "@/lib/utils";

function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
	return (
		<textarea
			data-slot="textarea"
			data-theme-surface="control"
			className={cn(
				"min-h-24 resize-y px-2.5 py-2",
				textControlClasses,
				textControlFocusClasses,
				className,
			)}
			{...props}
		/>
	);
}

export { Textarea };
