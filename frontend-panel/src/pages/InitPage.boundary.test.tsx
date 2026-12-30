import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_BRANDING } from "@/lib/branding";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { useInitStatusStore } from "@/stores/initStatusStore";
import type { AuthUserInfo } from "@/types/api";
import InitPage from "./InitPage";

const authServiceMock = vi.hoisted(() => ({
	check: vi.fn(),
	me: vi.fn(),
	setup: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const translationMock = vi.hoisted(() => ({
	i18n: {
		changeLanguage: vi.fn(),
		language: "en-US",
	},
	t: (key: string) => key,
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

vi.mock("react-i18next", () => ({
	initReactI18next: {
		init: vi.fn(),
		type: "3rdParty",
	},
	useTranslation: () => translationMock,
}));

const adminUser: AuthUserInfo = {
	email: "admin@example.com",
	id: 1,
	profile: {
		avatar: {
			source: "none",
			url_1024: null,
			url_512: null,
			version: 0,
		},
		display_name: null,
	},
	role: "admin",
	status: "active",
	username: "admin",
};

function renderInitPage() {
	return render(
		<MemoryRouter initialEntries={["/app/init"]}>
			<InitPage />
		</MemoryRouter>,
	);
}

function fillValidIdentity() {
	fireEvent.change(screen.getByLabelText("login.username"), {
		target: { value: "admin" },
	});
	fireEvent.change(screen.getByLabelText("login.email"), {
		target: { value: "admin@example.com" },
	});
	fireEvent.change(screen.getByLabelText("login.password"), {
		target: { value: "secret-password" },
	});
	fireEvent.change(screen.getByLabelText("login.confirmPassword"), {
		target: { value: "secret-password" },
	});
}

function setPublicSiteUrl(value: string) {
	fireEvent.change(screen.getByLabelText("init.publicSiteUrl"), {
		target: { value },
	});
}

describe("InitPage boundary behavior", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		useInitStatusStore.getState().reset();
		useInitStatusStore.setState({
			checking: false,
			initialized: false,
			error: null,
		});
		authServiceMock.setup.mockResolvedValue({ expires_in: 3600 });
		authServiceMock.me.mockResolvedValue(adminUser);
	});

	it("validates every public site URL failure mode", () => {
		renderInitPage();

		setPublicSiteUrl("");
		expect(screen.getByText("init.publicSiteUrlRequired")).toBeInTheDocument();

		setPublicSiteUrl("ftp://skin.example.com");
		expect(screen.getByText("init.publicSiteUrlProtocol")).toBeInTheDocument();

		setPublicSiteUrl("https://skin.example.com/?ref=1");
		expect(
			screen.getByText("init.publicSiteUrlOriginOnly"),
		).toBeInTheDocument();

		setPublicSiteUrl("not a url");
		expect(screen.getByText("init.publicSiteUrlInvalid")).toBeInTheDocument();
	});

	it("warns for remote HTTP origins and accepts loopback HTTP origins", () => {
		renderInitPage();
		fillValidIdentity();

		setPublicSiteUrl("http://skin.example.com");
		expect(
			screen.getByText("init.publicSiteUrlHttpWarning"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "init.createAdmin" }),
		).not.toBeDisabled();

		setPublicSiteUrl("http://127.0.0.1:8080");
		expect(
			screen.queryByText("init.publicSiteUrlHttpWarning"),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "init.createAdmin" }),
		).not.toBeDisabled();

		setPublicSiteUrl("http://[::1]:8080");
		expect(
			screen.queryByText("init.publicSiteUrlHttpWarning"),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "init.createAdmin" }),
		).not.toBeDisabled();
	});

	it("toggles password visibility", () => {
		renderInitPage();
		const password = screen.getByLabelText("login.password");
		expect(password).toHaveAttribute("type", "password");

		fireEvent.click(screen.getByRole("button", { name: "login.showPassword" }));
		expect(password).toHaveAttribute("type", "text");
		expect(
			screen.getByRole("button", { name: "login.hidePassword" }),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "login.hidePassword" }));
		expect(password).toHaveAttribute("type", "password");
	});

	it("clears the confirm-password error when the field becomes empty", () => {
		renderInitPage();
		const confirmPassword = screen.getByLabelText("login.confirmPassword");

		fireEvent.change(confirmPassword, { target: { value: "different" } });
		expect(screen.getByText("login.passwordMismatch")).toBeInTheDocument();

		fireEvent.change(confirmPassword, { target: { value: "" } });
		expect(
			screen.getByText("login.validationConfirmRequired"),
		).toBeInTheDocument();
	});

	it("rejects an invalid form submit with validation errors and a toast", async () => {
		renderInitPage();
		const form = screen
			.getByRole("button", { name: "init.createAdmin" })
			.closest("form");
		if (!form) throw new Error("Expected init form");

		fireEvent.submit(form);

		expect(toastMock.error).toHaveBeenCalledWith("login.validationFailed");
		expect(
			await screen.findByText("login.validationUsernameChars"),
		).toBeInTheDocument();
		expect(
			screen.getByText("login.validationEmailInvalid"),
		).toBeInTheDocument();
		expect(
			screen.getByText("login.validationPasswordLength"),
		).toBeInTheDocument();
		expect(
			screen.getByText("login.validationConfirmRequired"),
		).toBeInTheDocument();
		expect(authServiceMock.setup).not.toHaveBeenCalled();
	});

	it("rejects an invalid public site URL on submit without calling setup", () => {
		renderInitPage();
		fillValidIdentity();
		setPublicSiteUrl("https://skin.example.com/app");
		const form = screen
			.getByRole("button", { name: "init.createAdmin" })
			.closest("form");
		if (!form) throw new Error("Expected init form");

		fireEvent.submit(form);

		expect(toastMock.error).toHaveBeenCalledWith(
			"init.publicSiteUrlOriginOnly",
		);
		expect(authServiceMock.setup).not.toHaveBeenCalled();
	});

	it("reports setup failures and re-enables the form", async () => {
		authServiceMock.setup.mockRejectedValueOnce(new Error("setup exploded"));
		renderInitPage();
		fillValidIdentity();

		fireEvent.click(screen.getByRole("button", { name: "init.createAdmin" }));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("setup exploded"),
		);
		expect(authServiceMock.setup).toHaveBeenCalledTimes(1);
		expect(
			screen.getByRole("button", { name: "init.createAdmin" }),
		).not.toBeDisabled();
	});

	it("shows a loading submit while setup is in flight", async () => {
		let resolveSetup: (value: { expires_in: number }) => void = () => undefined;
		authServiceMock.setup.mockReturnValueOnce(
			new Promise((resolve) => {
				resolveSetup = resolve;
			}),
		);
		renderInitPage();
		fillValidIdentity();

		const submit = screen.getByRole("button", { name: "init.createAdmin" });
		fireEvent.click(submit);
		await waitFor(() => expect(submit).toBeDisabled());

		resolveSetup({ expires_in: 3600 });
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("init.setupComplete"),
		);
	});

	it("falls back to the brand name when the branding title is empty and uses the custom title otherwise", () => {
		useFrontendConfigStore.setState({
			branding: { ...DEFAULT_BRANDING, title: "" },
		});
		const { unmount } = renderInitPage();
		expect(screen.getAllByText("brand.name").length).toBeGreaterThan(0);
		unmount();

		useFrontendConfigStore.setState({
			branding: { ...DEFAULT_BRANDING, title: "Custom Skin Site" },
		});
		renderInitPage();
		expect(screen.getAllByText("Custom Skin Site").length).toBeGreaterThan(0);
	});
});
