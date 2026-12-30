const BACKDROP_FADE =
	"radial-gradient(ellipse at 50% 48%, black 48%, transparent 100%)";

/**
 * Decorative stage used by the overview identity spotlight: soft sky wash,
 * tilted orbit ring, floating blocks, cloud puffs and a ground shadow. The sky
 * wash fades out through a mask so the spotlight blends into the card instead
 * of drawing its own boxed boundary. The character canvas renders above this
 * layer, so the shadow stays behind the feet while the ring wraps around the
 * silhouette.
 */
export function PreviewShowcaseBackdrop() {
	return (
		<div
			data-theme-surface="preview-stage"
			data-testid="preview-showcase-backdrop"
			aria-hidden="true"
			className="absolute inset-0 overflow-hidden"
		>
			<div
				className="absolute inset-0 bg-gradient-to-br from-primary-soft via-primary-soft/60 to-secondary/40"
				style={{
					WebkitMaskImage: BACKDROP_FADE,
					maskImage: BACKDROP_FADE,
				}}
			/>

			<div className="absolute top-[46%] left-1/2 h-[54%] w-[88%] -translate-x-1/2 -translate-y-1/2 rotate-[-18deg] rounded-[50%] border border-primary/25" />

			<div className="absolute top-[12%] left-[10%] h-3.5 w-10 rounded-full bg-card/65 blur-[1px]" />
			<div className="absolute bottom-[14%] left-[7%] h-5 w-14 rounded-full bg-card/80 blur-[1px]" />
			<div className="absolute bottom-[18%] left-[14%] h-4 w-9 rounded-full bg-card/70 blur-[1px]" />
			<div className="absolute bottom-[12%] right-[6%] h-6 w-16 rounded-full bg-card/80 blur-[1px]" />
			<div className="absolute bottom-[17%] right-[16%] h-5 w-10 rounded-full bg-card/70 blur-[1px]" />

			<div className="absolute top-[38%] left-[13%] size-3.5 rotate-[22deg] rounded-[4px] bg-primary/25" />
			<div className="absolute top-[68%] left-[21%] size-2.5 rotate-[-14deg] rounded-[3px] bg-primary/20" />
			<div className="absolute top-[42%] right-[12%] size-5 rotate-[18deg] rounded-[5px] bg-primary/20" />
			<div className="absolute top-[64%] right-[22%] size-3 rotate-[-20deg] rounded-[4px] bg-primary/25" />
			<div className="absolute top-[9%] left-[42%] size-2 rotate-[30deg] rounded-[3px] bg-primary/20" />
			<div className="absolute right-[8%] bottom-[26%] size-2 rotate-[-10deg] rounded-[2px] bg-primary/15" />

			<div className="absolute bottom-[4%] left-1/2 h-5 w-24 -translate-x-1/2 rounded-[50%] bg-foreground/10 blur-md dark:bg-background/70" />
			<div className="absolute bottom-[5%] left-1/2 h-2.5 w-14 -translate-x-1/2 rounded-[50%] bg-foreground/10 blur-[2px] dark:bg-background/60" />
		</div>
	);
}
