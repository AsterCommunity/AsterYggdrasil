import { fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { Input } from "./input";
import { Textarea } from "./textarea";

describe("Input", () => {
	it("renders with merged classes and forwards change/ref handlers", () => {
		const onChange = vi.fn();
		const ref = createRef<HTMLInputElement>();
		render(
			<Input
				aria-label="Name"
				className="custom-input"
				ref={ref}
				onChange={onChange}
			/>,
		);
		const input = screen.getByLabelText("Name");
		expect(input).toHaveAttribute("data-slot", "input");
		expect(input).toHaveClass("custom-input");
		expect(ref.current).toBe(input);
		fireEvent.change(input, { target: { value: "Alex" } });
		expect(onChange).toHaveBeenCalledTimes(1);
	});

	it("restores the captured text selection across controlled updates", () => {
		const { rerender } = render(
			<Input aria-label="Name" value="hello" onChange={vi.fn()} />,
		);
		const input = screen.getByLabelText("Name") as HTMLInputElement;
		input.focus();
		input.setSelectionRange(1, 3, "backward");
		fireEvent.select(input);

		rerender(
			<Input aria-label="Name" value="hello world" onChange={vi.fn()} />,
		);
		expect(input.selectionStart).toBe(1);
		expect(input.selectionEnd).toBe(3);
		expect(input.selectionDirection).toBe("backward");
	});

	it("captures keyboard and mouse selection only while focused and clears on blur", () => {
		const onKeyUp = vi.fn();
		const onMouseUp = vi.fn();
		const onBlur = vi.fn();
		const { rerender } = render(
			<Input
				aria-label="Name"
				value="hello"
				onBlur={onBlur}
				onChange={vi.fn()}
				onKeyUp={onKeyUp}
				onMouseUp={onMouseUp}
			/>,
		);
		const input = screen.getByLabelText("Name") as HTMLInputElement;
		fireEvent.keyUp(input);
		fireEvent.mouseUp(input);
		expect(onKeyUp).toHaveBeenCalledTimes(1);
		expect(onMouseUp).toHaveBeenCalledTimes(1);

		input.focus();
		input.setSelectionRange(2, 4);
		fireEvent.keyUp(input);
		fireEvent.blur(input);
		expect(onBlur).toHaveBeenCalledTimes(1);
		rerender(
			<Input
				aria-label="Name"
				value="changed"
				onChange={vi.fn()}
				onKeyUp={onKeyUp}
				onMouseUp={onMouseUp}
			/>,
		);
		expect(input.selectionStart).toBe(input.value.length);
		expect(input.selectionEnd).toBe(input.value.length);
	});

	it("handles non-text inputs without selection APIs", () => {
		render(<Input aria-label="Count" type="number" defaultValue="3" />);
		const input = screen.getByLabelText("Count") as HTMLInputElement;
		expect(input).toHaveAttribute("type", "number");
		fireEvent.change(input, { target: { value: "4" } });
		expect(input).toHaveValue(4);
	});
});

describe("Textarea", () => {
	it("renders with shared control classes and forwards changes", () => {
		const onChange = vi.fn();
		render(
			<Textarea
				aria-label="Bio"
				className="custom-textarea"
				onChange={onChange}
			/>,
		);
		const textarea = screen.getByLabelText("Bio");
		expect(textarea).toHaveAttribute("data-slot", "textarea");
		expect(textarea).toHaveClass("custom-textarea");
		fireEvent.change(textarea, { target: { value: "Hello" } });
		expect(onChange).toHaveBeenCalledTimes(1);
		expect(textarea).toHaveValue("Hello");
	});
});
