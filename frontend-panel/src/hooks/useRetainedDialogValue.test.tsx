import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useRetainedDialogValue } from "./useRetainedDialogValue";

describe("useRetainedDialogValue", () => {
	it("retains the last value while closing and clears after the exit completes", () => {
		const first = { id: 1 };
		const { result, rerender } = renderHook(
			({ open, value }: { open: boolean; value: { id: number } | null }) =>
				useRetainedDialogValue(value, open),
			{ initialProps: { open: true, value: first } },
		);
		expect(result.current.retainedValue).toBe(first);

		rerender({ open: false, value: first });
		expect(result.current.retainedValue).toBe(first);

		rerender({ open: false, value: null });
		expect(result.current.retainedValue).toBe(first);

		act(() => result.current.handleOpenChangeComplete(false));
		expect(result.current.retainedValue).toBeNull();
	});

	it("replaces the retained value when a new one arrives and clears it when opened with null", () => {
		const first = { id: 1 };
		const second = { id: 2 };
		const { result, rerender } = renderHook(
			({ open, value }: { open: boolean; value: { id: number } | null }) =>
				useRetainedDialogValue(value, open),
			{ initialProps: { open: true, value: first } },
		);

		rerender({ open: true, value: second });
		expect(result.current.retainedValue).toBe(second);

		rerender({ open: true, value: null });
		expect(result.current.retainedValue).toBeNull();

		act(() => result.current.handleOpenChangeComplete(true));
		expect(result.current.retainedValue).toBeNull();
	});

	it("keeps null when starting closed with no value", () => {
		const { result } = renderHook(() =>
			useRetainedDialogValue<string>(null, false),
		);
		expect(result.current.retainedValue).toBeNull();
		act(() => result.current.handleOpenChangeComplete(false));
		expect(result.current.retainedValue).toBeNull();
	});
});
