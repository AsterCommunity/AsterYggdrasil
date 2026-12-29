import { useEffect, useLayoutEffect, useRef, useState } from "react";

export type SlidingIndicatorRect = {
	height: number;
	left: number;
	top: number;
	width: number;
};

export function useSlidingIndicator(activeKey: string, itemSelector: string) {
	const containerRef = useRef<HTMLDivElement | null>(null);
	const [rect, setRect] = useState<SlidingIndicatorRect | null>(null);
	const [transitionEnabled, setTransitionEnabled] = useState(false);

	useEffect(() => {
		if (!rect) {
			setTransitionEnabled(false);
			return;
		}
		if (transitionEnabled) return;
		const frame = requestAnimationFrame(() => setTransitionEnabled(true));
		return () => cancelAnimationFrame(frame);
	}, [rect, transitionEnabled]);

	// biome-ignore lint/correctness/useExhaustiveDependencies: re-measure when the active item or selector changes
	useLayoutEffect(() => {
		const container = containerRef.current;
		if (!container) return;
		const measure = () => {
			const active = container.querySelector<HTMLElement>(itemSelector);
			if (!active) {
				setRect(null);
				return;
			}
			const containerRect = container.getBoundingClientRect();
			const activeRect = active.getBoundingClientRect();
			setRect({
				height: activeRect.height,
				left: activeRect.left - containerRect.left,
				top: activeRect.top - containerRect.top,
				width: activeRect.width,
			});
		};
		measure();
		window.addEventListener("resize", measure);
		const observer =
			typeof ResizeObserver === "undefined"
				? null
				: new ResizeObserver(measure);
		observer?.observe(container);
		return () => {
			window.removeEventListener("resize", measure);
			observer?.disconnect();
		};
	}, [activeKey, itemSelector]);

	return { containerRef, rect, transitionEnabled };
}

export function slidingIndicatorStyle(rect: SlidingIndicatorRect | null) {
	return {
		height: rect?.height ?? 0,
		transform: `translate3d(${rect?.left ?? 0}px, ${rect?.top ?? 0}px, 0px)`,
		width: rect?.width ?? 0,
	};
}
