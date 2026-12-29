/** Shared focus, invalid and disabled sizing for text-like controls. */
export const textControlFocusClasses =
	"focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40";

export const textControlClasses =
	"w-full min-w-0 rounded-lg border border-input/80 bg-card/70 text-base shadow-xs transition-[background-color,border-color,box-shadow] outline-none placeholder:text-muted-foreground focus-visible:bg-background disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-muted/60 disabled:opacity-60 md:text-sm dark:bg-input/25 dark:shadow-none dark:focus-visible:bg-input/35 dark:disabled:bg-input/80";
