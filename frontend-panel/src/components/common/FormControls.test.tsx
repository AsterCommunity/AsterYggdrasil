import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
	Field,
	NativeSelectField,
	TextareaField,
	TextField,
} from "./FormControls";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

describe("FormControls", () => {
	it("renders labels, required markers, descriptions, errors, and inferred ids", () => {
		render(
			<Field
				description="Help text"
				descriptionId="desc"
				error="Bad value"
				errorId="err"
				label="Name"
				required
			>
				<input id="name" />
			</Field>,
		);
		expect(screen.getByLabelText("Name *")).toHaveAttribute("id", "name");
		expect(screen.getByText("Help text")).toHaveAttribute("id", "desc");
		expect(screen.getByText("Bad value")).toHaveAttribute("id", "err");
	});

	it("wires TextField and TextareaField change handlers and generated ids", () => {
		const onText = vi.fn();
		const onArea = vi.fn();
		render(
			<>
				<TextField
					label="Display Name"
					onChange={onText}
					placeholder="Your name"
				/>
				<TextareaField label="Bio Text" onChange={onArea} rows={3} />
			</>,
		);
		const input = screen.getByPlaceholderText("Your name");
		expect(input).toHaveAttribute("id", "display-name");
		fireEvent.change(input, { target: { value: "Alex" } });
		expect(onText).toHaveBeenCalledWith("Alex");

		const area = screen.getByLabelText("Bio Text");
		expect(area).toHaveAttribute("id", "bio-text");
		expect(area).toHaveAttribute("rows", "3");
		fireEvent.change(area, { target: { value: "Hello" } });
		expect(onArea).toHaveBeenCalledWith("Hello");
	});

	it("renders native select options and forwards changes", () => {
		const onChange = vi.fn();
		render(
			<NativeSelectField
				label="Theme Mode"
				value="light"
				onChange={onChange}
				options={[
					{ label: "Light", value: "light" },
					{ label: "Dark", value: "dark" },
				]}
			/>,
		);
		const select = screen.getByLabelText("Theme Mode");
		expect(select).toHaveAttribute("id", "theme-mode");
		expect(select).toHaveValue("light");
		fireEvent.change(select, { target: { value: "dark" } });
		expect(onChange).toHaveBeenCalledWith("dark");
	});
});
