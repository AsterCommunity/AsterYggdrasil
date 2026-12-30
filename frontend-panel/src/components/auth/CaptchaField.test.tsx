import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CaptchaField } from "./CaptchaField";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string) => key,
	}),
}));

function renderField(
	overrides: Partial<Parameters<typeof CaptchaField>[0]> = {},
) {
	const props = {
		answer: "",
		disabled: false,
		error: undefined,
		imageBase64: "data:image/png;base64,abc",
		loading: false,
		loadError: null,
		onAnswerChange: vi.fn(),
		onRefresh: vi.fn(),
		...overrides,
	};
	render(<CaptchaField {...props} />);
	return props;
}

describe("CaptchaField", () => {
	it("renders the image, answer input, and updates", () => {
		const props = renderField({ answer: "ab" });
		const input = screen.getByLabelText("login.captcha");
		expect(input).toHaveValue("ab");
		expect(
			screen.getByRole("img", { name: "login.captchaImageAlt" }),
		).toHaveAttribute("src", "data:image/png;base64,abc");
		fireEvent.change(input, { target: { value: "cd" } });
		expect(props.onAnswerChange).toHaveBeenCalledWith("cd");
		fireEvent.click(
			screen.getByRole("button", { name: "login.refreshCaptcha" }),
		);
		expect(props.onRefresh).toHaveBeenCalledTimes(1);
	});

	it("shows loading skeleton, unavailable text, and disabled states", () => {
		renderField({ answer: "", imageBase64: null, loading: true });
		const input = screen.getByLabelText("login.captcha");
		expect(input).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "login.refreshCaptcha" }),
		).toBeDisabled();
		expect(screen.queryByRole("img")).not.toBeInTheDocument();
	});

	it("shows unavailable copy and associated validation errors", () => {
		renderField({
			answer: "",
			error: "Wrong captcha",
			imageBase64: null,
			loadError: "Captcha down",
			loading: false,
		});
		const input = screen.getByLabelText("login.captcha");
		expect(input).toHaveAttribute("aria-invalid", "true");
		expect(input).toHaveAttribute("aria-describedby", "captcha-answer-error");
		expect(screen.getByText("login.captchaUnavailable")).toBeInTheDocument();
		expect(screen.getByText("Wrong captcha")).toBeInTheDocument();
		expect(screen.getByText("Captcha down")).toBeInTheDocument();
	});
});
