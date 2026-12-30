import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	AnimateHeight,
	AnimateInlineSwap,
	AnimateMeasuredHeight,
	AnimateSwap,
	AnimateText,
} from "./authAnimations";

function mockAnimationFrame() {
	let nextFrame = 1;
	const callbacks = new Map<number, FrameRequestCallback>();

	const requestAnimationFrame = vi
		.spyOn(window, "requestAnimationFrame")
		.mockImplementation((callback) => {
			const id = nextFrame;
			nextFrame += 1;
			callbacks.set(id, callback);
			return id;
		});
	const cancelAnimationFrame = vi
		.spyOn(window, "cancelAnimationFrame")
		.mockImplementation((id) => {
			callbacks.delete(id);
		});

	const takeFirst = () => {
		const entry = callbacks.entries().next().value as
			| [number, FrameRequestCallback]
			| undefined;
		if (!entry) return null;
		const [id, callback] = entry;
		callbacks.delete(id);
		return callback;
	};

	return {
		cancelAnimationFrame,
		flushAll: () => {
			// rAF chains schedule the next frame from inside the previous one,
			// so keep draining until the queue is empty.
			let guard = 0;
			while (callbacks.size > 0 && guard < 10) {
				const callback = takeFirst();
				if (!callback) break;
				callback(performance.now());
				guard += 1;
			}
		},
		flushOne: () => {
			const callback = takeFirst();
			if (!callback) return false;
			callback(performance.now());
			return true;
		},
		requestAnimationFrame,
	};
}

function mockMeasuredRects() {
	let contentHeight = 100;
	const containerHeights = new WeakMap<Element, number>();
	const spy = vi
		.spyOn(HTMLElement.prototype, "getBoundingClientRect")
		.mockImplementation(function (this: HTMLElement) {
			const height = this.classList.contains("measured-content")
				? contentHeight
				: this.classList.contains("measured-container")
					? (containerHeights.get(this) ?? 100)
					: 0;
			return {
				bottom: height,
				height,
				left: 0,
				right: 0,
				toJSON: () => ({}),
				top: 0,
				width: 0,
				x: 0,
				y: 0,
			} as DOMRect;
		});

	return {
		setContentHeight: (height: number) => {
			contentHeight = height;
		},
		setContainerHeight: (element: Element, height: number) => {
			containerHeights.set(element, height);
		},
		spy,
	};
}

afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
	vi.mocked(window.matchMedia).mockImplementation((query: string) => ({
		matches: false,
		media: query,
		onchange: null,
		addEventListener: vi.fn(),
		removeEventListener: vi.fn(),
		addListener: vi.fn(),
		removeListener: vi.fn(),
		dispatchEvent: vi.fn(),
	}));
});

describe("AnimateHeight", () => {
	it("renders nothing while closed and never mounts children", () => {
		render(
			<AnimateHeight show={false}>
				<div>Filters</div>
			</AnimateHeight>,
		);

		expect(screen.queryByText("Filters")).not.toBeInTheDocument();
	});

	it("opens through two animation frames and only unmounts after the close transition ends", () => {
		const frames = mockAnimationFrame();
		const { container, rerender } = render(
			<AnimateHeight show={false}>
				<div>Filters</div>
			</AnimateHeight>,
		);

		rerender(
			<AnimateHeight show>
				<div>Filters</div>
			</AnimateHeight>,
		);
		expect(screen.getByText("Filters")).toBeInTheDocument();
		const wrapper = container.firstElementChild as HTMLElement;
		expect(wrapper.style.gridTemplateRows).toBe("0fr");
		expect(wrapper.style.opacity).toBe("0");

		act(() => {
			frames.flushAll();
		});
		expect(wrapper.style.gridTemplateRows).toBe("1fr");
		expect(wrapper.style.opacity).toBe("1");

		// The transition end of the opening animation must keep children mounted.
		act(() => {
			wrapper.dispatchEvent(new Event("transitionend", { bubbles: true }));
		});
		expect(screen.getByText("Filters")).toBeInTheDocument();

		rerender(
			<AnimateHeight show={false}>
				<div>Filters</div>
			</AnimateHeight>,
		);
		expect(wrapper.style.gridTemplateRows).toBe("0fr");
		expect(wrapper.style.opacity).toBe("0");
		expect(screen.getByText("Filters")).toBeInTheDocument();

		act(() => {
			wrapper.dispatchEvent(new Event("transitionend", { bubbles: true }));
		});
		expect(screen.queryByText("Filters")).not.toBeInTheDocument();
	});

	it("starts open without animating in when initially shown", () => {
		mockAnimationFrame();
		const { container } = render(
			<AnimateHeight show>
				<div>Filters</div>
			</AnimateHeight>,
		);

		expect(screen.getByText("Filters")).toBeInTheDocument();
		const wrapper = container.firstElementChild as HTMLElement;
		expect(wrapper.style.gridTemplateRows).toBe("1fr");
		expect(wrapper.style.opacity).toBe("1");
	});
});

describe("AnimateMeasuredHeight", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	it("animates height changes, clears styles after the duration, and applies custom classes", () => {
		const frames = mockAnimationFrame();
		const rects = mockMeasuredRects();
		const { container, rerender } = render(
			<AnimateMeasuredHeight
				className="measured-container outer-extra"
				contentClassName="measured-content inner-extra"
			>
				<div>Panel A</div>
			</AnimateMeasuredHeight>,
		);

		const outer = container.firstElementChild as HTMLElement;
		expect(outer).toHaveClass("flow-root", "measured-container", "outer-extra");
		expect(outer.firstElementChild).toHaveClass(
			"measured-content",
			"inner-extra",
		);
		expect(outer.style.height).toBe("");

		rects.setContentHeight(200);
		rerender(
			<AnimateMeasuredHeight
				className="measured-container"
				contentClassName="measured-content"
			>
				<div>Panel B</div>
			</AnimateMeasuredHeight>,
		);

		expect(outer.style.height).toBe("100px");
		expect(outer.style.overflow).toBe("hidden");
		expect(outer.style.transitionProperty).toBe("height");
		expect(outer.style.transitionDuration).toBe("220ms");
		expect(outer.style.transitionTimingFunction).toBe(
			"cubic-bezier(0.22, 1, 0.36, 1)",
		);

		act(() => {
			frames.flushOne();
		});
		expect(outer.style.height).toBe("200px");

		act(() => {
			vi.advanceTimersByTime(220);
		});
		expect(outer.style.height).toBe("");
		expect(outer.style.overflow).toBe("");
		expect(outer.style.transitionProperty).toBe("");
	});

	it("does not animate between heights that round to the same layout value", () => {
		mockAnimationFrame();
		const rects = mockMeasuredRects();
		// 100.4 and 100.1 both ceil to 101.
		rects.setContentHeight(100.4);
		const { container, rerender } = render(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel A</div>
			</AnimateMeasuredHeight>,
		);
		const outer = container.firstElementChild as HTMLElement;

		rects.setContentHeight(100.1);
		rerender(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel B</div>
			</AnimateMeasuredHeight>,
		);

		expect(outer.style.height).toBe("");
		expect(outer.style.transitionProperty).toBe("");
	});

	it("skips the transition when reduced motion is preferred", () => {
		mockAnimationFrame();
		const rects = mockMeasuredRects();
		vi.mocked(window.matchMedia).mockImplementation((query: string) => ({
			matches: query === "(prefers-reduced-motion: reduce)",
			media: query,
			onchange: null,
			addEventListener: vi.fn(),
			removeEventListener: vi.fn(),
			addListener: vi.fn(),
			removeListener: vi.fn(),
			dispatchEvent: vi.fn(),
		}));
		const { container, rerender } = render(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel A</div>
			</AnimateMeasuredHeight>,
		);
		const outer = container.firstElementChild as HTMLElement;

		rects.setContentHeight(240);
		rerender(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel B</div>
			</AnimateMeasuredHeight>,
		);

		expect(outer.style.height).toBe("");
		expect(outer.style.transitionDuration).toBe("");
	});

	it("cancels the in-flight frame and timer when the target height changes again", () => {
		const frames = mockAnimationFrame();
		const rects = mockMeasuredRects();
		const { container, rerender } = render(
			<AnimateMeasuredHeight
				className="measured-container"
				contentClassName="measured-content"
			>
				<div>Panel A</div>
			</AnimateMeasuredHeight>,
		);
		const outer = container.firstElementChild as HTMLElement;
		const firstAnimationFrame = vi.mocked(frames.requestAnimationFrame);

		rects.setContentHeight(200);
		rerender(
			<AnimateMeasuredHeight
				className="measured-container"
				contentClassName="measured-content"
			>
				<div>Panel B</div>
			</AnimateMeasuredHeight>,
		);
		// Grab the first scheduled frame before replacing the animation.
		const firstCallback = firstAnimationFrame.mock.calls.at(-1)?.[0];
		expect(firstCallback).toBeTypeOf("function");
		rects.setContainerHeight(outer, 175);
		rects.setContentHeight(300);
		rerender(
			<AnimateMeasuredHeight
				className="measured-container"
				contentClassName="measured-content"
			>
				<div>Panel C</div>
			</AnimateMeasuredHeight>,
		);

		expect(frames.cancelAnimationFrame).toHaveBeenCalled();
		expect(outer.style.height).toBe("175px");

		// A canceled frame that somehow fires late must not write its stale height.
		act(() => {
			firstCallback?.(performance.now());
		});
		expect(outer.style.height).toBe("175px");

		act(() => {
			frames.flushOne();
		});
		expect(outer.style.height).toBe("300px");

		act(() => {
			vi.advanceTimersByTime(220);
		});
		expect(outer.style.height).toBe("");
	});

	it("cancels pending animation work on unmount", () => {
		const frames = mockAnimationFrame();
		const rects = mockMeasuredRects();
		const { rerender, unmount } = render(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel A</div>
			</AnimateMeasuredHeight>,
		);

		rects.setContentHeight(220);
		rerender(
			<AnimateMeasuredHeight contentClassName="measured-content">
				<div>Panel B</div>
			</AnimateMeasuredHeight>,
		);
		expect(vi.getTimerCount()).toBeGreaterThan(0);

		unmount();

		expect(frames.cancelAnimationFrame).toHaveBeenCalled();
		// The 220ms completion timer was cleared during unmount.
		expect(vi.getTimerCount()).toBe(0);
	});

	it("tracks content resizes through ResizeObserver while no animation is running", () => {
		const frames = mockAnimationFrame();
		const rects = mockMeasuredRects();
		let observerCallback: ResizeObserverCallback | null = null;
		let disconnected = false;
		class TestResizeObserver {
			constructor(callback: ResizeObserverCallback) {
				observerCallback = callback;
			}
			disconnect() {
				disconnected = true;
			}
			observe() {}
			unobserve() {}
		}
		const originalResizeObserver = globalThis.ResizeObserver;
		globalThis.ResizeObserver =
			TestResizeObserver as unknown as typeof ResizeObserver;

		try {
			const { container, rerender, unmount } = render(
				<AnimateMeasuredHeight contentClassName="measured-content">
					<div>Panel A</div>
				</AnimateMeasuredHeight>,
			);
			const outer = container.firstElementChild as HTMLElement;
			expect(observerCallback).not.toBeNull();

			// The observer records the resized height as the baseline, so the
			// next render with the same height does not animate.
			rects.setContentHeight(150);
			act(() => {
				observerCallback?.([], {} as ResizeObserver);
			});
			rerender(
				<AnimateMeasuredHeight contentClassName="measured-content">
					<div>Panel A resized</div>
				</AnimateMeasuredHeight>,
			);
			expect(outer.style.height).toBe("");
			expect(frames.requestAnimationFrame).not.toHaveBeenCalled();

			// While an animation is in flight the container owns the height and
			// the observer must not overwrite the baseline.
			rects.setContentHeight(260);
			rerender(
				<AnimateMeasuredHeight contentClassName="measured-content">
					<div>Panel B</div>
				</AnimateMeasuredHeight>,
			);
			expect(outer.style.height).toBe("150px");
			act(() => {
				observerCallback?.([], {} as ResizeObserver);
			});
			expect(outer.style.height).toBe("150px");

			unmount();
			expect(disconnected).toBe(true);
		} finally {
			globalThis.ResizeObserver = originalResizeObserver;
		}
	});

	it("skips the observer setup when ResizeObserver is unavailable", () => {
		mockAnimationFrame();
		const rects = mockMeasuredRects();
		const originalResizeObserver = globalThis.ResizeObserver;
		globalThis.ResizeObserver = undefined as unknown as typeof ResizeObserver;
		try {
			const { container } = render(
				<AnimateMeasuredHeight contentClassName="measured-content">
					<div>Panel A</div>
				</AnimateMeasuredHeight>,
			);
			expect(container.firstElementChild).toHaveClass("flow-root");
			rects.setContentHeight(120);
		} finally {
			globalThis.ResizeObserver = originalResizeObserver;
		}
	});
});

describe("AnimateText", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	it("keeps the previous text visible until the fade delay completes", () => {
		const { rerender } = render(<AnimateText text="Hello" className="title" />);
		const label = screen.getByText("Hello");
		expect(label).toHaveClass("opacity-100", "translate-y-0", "title");

		rerender(<AnimateText text="World" className="title" />);
		expect(screen.getByText("Hello")).toHaveClass(
			"opacity-0",
			"-translate-y-1",
			"title",
		);
		expect(screen.queryByText("World")).not.toBeInTheDocument();

		act(() => {
			vi.advanceTimersByTime(149);
		});
		expect(screen.getByText("Hello")).toBeInTheDocument();

		act(() => {
			vi.advanceTimersByTime(1);
		});
		expect(screen.getByText("World")).toHaveClass(
			"opacity-100",
			"translate-y-0",
		);
	});

	it("cancels a pending swap when the text changes again and cleans up on unmount", () => {
		const { rerender, unmount } = render(<AnimateText text="One" />);

		rerender(<AnimateText text="Two" />);
		act(() => {
			vi.advanceTimersByTime(100);
		});
		rerender(<AnimateText text="Three" />);
		act(() => {
			vi.advanceTimersByTime(149);
		});
		expect(screen.getByText("One")).toBeInTheDocument();
		expect(screen.queryByText("Two")).not.toBeInTheDocument();

		act(() => {
			vi.advanceTimersByTime(1);
		});
		expect(screen.getByText("Three")).toBeInTheDocument();

		rerender(<AnimateText text="Four" />);
		unmount();
		expect(vi.getTimerCount()).toBe(0);
	});

	it("does not animate when the same text is re-rendered", () => {
		const { rerender } = render(<AnimateText text="Same" />);
		rerender(<AnimateText text="Same" />);

		expect(screen.getByText("Same")).toHaveClass(
			"opacity-100",
			"translate-y-0",
		);
	});
});

describe("AnimateSwap", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	it("updates children in place when the active key does not change", () => {
		const { rerender } = render(
			<AnimateSwap activeKey="profile">
				<div>First body</div>
			</AnimateSwap>,
		);

		rerender(
			<AnimateSwap activeKey="profile">
				<div>Updated body</div>
			</AnimateSwap>,
		);

		expect(screen.getByText("Updated body")).toBeInTheDocument();
		expect(screen.queryByText("First body")).not.toBeInTheDocument();
		expect(screen.getByText("Updated body").parentElement).toHaveAttribute(
			"aria-hidden",
			"false",
		);
	});

	it("hides the old content, swaps after 180ms, and reveals the new content after two frames", () => {
		const frames = mockAnimationFrame();
		const { rerender } = render(
			<AnimateSwap activeKey="first">
				<div>First</div>
			</AnimateSwap>,
		);
		const wrapper = screen.getByText("First").parentElement as HTMLElement;

		rerender(
			<AnimateSwap activeKey="second">
				<div>Second</div>
			</AnimateSwap>,
		);
		expect(screen.getByText("First")).toBeInTheDocument();
		expect(screen.queryByText("Second")).not.toBeInTheDocument();
		expect(wrapper).toHaveAttribute("aria-hidden", "true");
		expect(wrapper).toHaveClass(
			"pointer-events-none",
			"translate-y-2",
			"opacity-0",
		);

		act(() => {
			vi.advanceTimersByTime(180);
		});
		expect(screen.getByText("Second")).toBeInTheDocument();
		expect(screen.queryByText("First")).not.toBeInTheDocument();
		expect(wrapper).toHaveAttribute("aria-hidden", "true");

		act(() => {
			frames.flushOne();
		});
		expect(wrapper).toHaveAttribute("aria-hidden", "true");
		act(() => {
			frames.flushOne();
		});
		expect(wrapper).toHaveAttribute("aria-hidden", "false");
		expect(wrapper).toHaveClass("translate-y-0", "opacity-100");
	});

	it("cancels a pending swap when the key changes again", () => {
		const frames = mockAnimationFrame();
		const { rerender } = render(
			<AnimateSwap activeKey="first">
				<div>First</div>
			</AnimateSwap>,
		);

		rerender(
			<AnimateSwap activeKey="second">
				<div>Second</div>
			</AnimateSwap>,
		);
		act(() => {
			vi.advanceTimersByTime(100);
		});
		rerender(
			<AnimateSwap activeKey="third">
				<div>Third</div>
			</AnimateSwap>,
		);
		act(() => {
			vi.advanceTimersByTime(179);
		});
		expect(screen.getByText("First")).toBeInTheDocument();

		act(() => {
			vi.advanceTimersByTime(1);
		});
		expect(screen.getByText("Third")).toBeInTheDocument();
		expect(screen.queryByText("Second")).not.toBeInTheDocument();
		act(() => {
			frames.flushAll();
		});
	});
});

describe("AnimateInlineSwap", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	it("renders inline, hides on key change, and reveals the swapped text", () => {
		const frames = mockAnimationFrame();
		const { container, rerender } = render(
			<AnimateInlineSwap activeKey="left">
				<span>Left</span>
			</AnimateInlineSwap>,
		);
		expect(container.firstElementChild?.tagName).toBe("SPAN");
		const wrapper = screen.getByText("Left").parentElement as HTMLElement;

		rerender(
			<AnimateInlineSwap activeKey="right">
				<span>Right</span>
			</AnimateInlineSwap>,
		);
		expect(screen.getByText("Left")).toBeInTheDocument();
		expect(wrapper).toHaveAttribute("aria-hidden", "true");
		expect(wrapper).toHaveClass(
			"pointer-events-none",
			"-translate-y-1",
			"opacity-0",
		);

		act(() => {
			vi.advanceTimersByTime(180);
		});
		expect(screen.getByText("Right")).toBeInTheDocument();
		expect(screen.queryByText("Left")).not.toBeInTheDocument();

		act(() => {
			frames.flushAll();
		});
		expect(wrapper).toHaveAttribute("aria-hidden", "false");
		expect(wrapper).toHaveClass("translate-y-0", "opacity-100");
	});

	it("updates children without hiding when the active key is unchanged", () => {
		const { rerender } = render(
			<AnimateInlineSwap activeKey="same">
				<span>Old</span>
			</AnimateInlineSwap>,
		);

		rerender(
			<AnimateInlineSwap activeKey="same">
				<span>New</span>
			</AnimateInlineSwap>,
		);

		expect(screen.getByText("New")).toBeInTheDocument();
		expect(screen.queryByText("Old")).not.toBeInTheDocument();
		expect(screen.getByText("New").parentElement).toHaveAttribute(
			"aria-hidden",
			"false",
		);
	});
});
