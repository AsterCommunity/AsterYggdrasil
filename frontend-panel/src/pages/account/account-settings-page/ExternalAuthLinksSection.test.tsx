import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import { deferred } from "@/test/deferred";
import type { ExternalAuthLinkInfo, ExternalAuthLinkPage } from "@/types/api";
import { ExternalAuthLinksSection } from "./ExternalAuthLinksSection";

const externalAuthServiceMock = vi.hoisted(() => ({
	deleteLink: vi.fn(),
	listLinksPage: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/externalAuthService", () => ({
	externalAuthService: externalAuthServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

function link(
	overrides: Partial<ExternalAuthLinkInfo> = {},
): ExternalAuthLinkInfo {
	return {
		id: 1,
		provider_id: 1,
		provider_key: "github-main",
		provider_display_name: "GitHub",
		provider_icon_url: null,
		provider_kind: "github",
		issuer: "https://github.com",
		subject: "subject-1",
		email_snapshot: null,
		display_name_snapshot: null,
		last_login_at: null,
		created_at: "2026-06-18T00:00:00.000Z",
		updated_at: "2026-06-18T00:00:00.000Z",
		...overrides,
	};
}

function linkPage(
	items: ExternalAuthLinkInfo[] = [],
	overrides: Partial<ExternalAuthLinkPage> = {},
): ExternalAuthLinkPage {
	return {
		items,
		limit: 20,
		total: items.length,
		...overrides,
	};
}

describe("ExternalAuthLinksSection", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
		externalAuthServiceMock.listLinksPage.mockResolvedValue(linkPage());
		externalAuthServiceMock.deleteLink.mockResolvedValue(undefined);
	});

	it("shows a loading state and disables refresh while links load", async () => {
		const pending = deferred<ExternalAuthLinkPage>();
		externalAuthServiceMock.listLinksPage.mockReturnValueOnce(pending.promise);

		render(<ExternalAuthLinksSection />);

		expect(
			screen.getByRole("heading", { name: "Linked identities" }),
		).toBeInTheDocument();
		expect(
			screen.getByText(
				"External auth identities that can sign in to this account.",
			),
		).toBeInTheDocument();
		expect(screen.getByText("Loading")).toBeInTheDocument();
		expect(
			screen.queryByText("No external auth identities are linked."),
		).not.toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeDisabled();
		expect(externalAuthServiceMock.listLinksPage).toHaveBeenCalledWith(
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);

		await act(async () => {
			pending.resolve(linkPage([link()]));
		});

		expect(await screen.findByText("GitHub")).toBeInTheDocument();
		expect(screen.queryByText("Loading")).not.toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
	});

	it("shows the empty state and hides pagination when no links exist", async () => {
		render(<ExternalAuthLinksSection />);

		expect(
			await screen.findByText("No external auth identities are linked."),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Unlink" }),
		).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Next page" }),
		).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Previous page" }),
		).not.toBeInTheDocument();
	});

	it("reports load failures with a toast and falls back to the empty state", async () => {
		externalAuthServiceMock.listLinksPage.mockRejectedValueOnce(
			new Error("network down"),
		);

		render(<ExternalAuthLinksSection />);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("network down"),
		);
		expect(
			await screen.findByText("No external auth identities are linked."),
		).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
	});

	it("renders provider details, kind icons, and snapshot fallbacks", async () => {
		const github = link({
			id: 1,
			provider_display_name: "GitHub",
			provider_kind: "github",
			provider_icon_url: "https://cdn.example.test/github.svg",
			email_snapshot: "octo@example.test",
			display_name_snapshot: "Octo Cat",
		});
		const google = link({
			id: 2,
			provider_display_name: "Google",
			provider_kind: "google",
			provider_icon_url: null,
			email_snapshot: null,
			display_name_snapshot: "G User",
			subject: "google-subject",
		});
		const unknown = link({
			id: 3,
			provider_display_name: "Mystery OAuth",
			provider_kind:
				"mystery" as unknown as ExternalAuthLinkInfo["provider_kind"],
			provider_icon_url: "",
			email_snapshot: null,
			display_name_snapshot: null,
			subject: "mystery-subject",
		});
		externalAuthServiceMock.listLinksPage.mockResolvedValueOnce(
			linkPage([github, google, unknown]),
		);

		const { container } = render(<ExternalAuthLinksSection />);

		expect(await screen.findByText("GitHub")).toBeInTheDocument();
		expect(screen.getByText("Google")).toBeInTheDocument();
		expect(screen.getByText("Mystery OAuth")).toBeInTheDocument();
		expect(screen.getByText("github")).toBeInTheDocument();
		expect(screen.getByText("google")).toBeInTheDocument();
		expect(screen.getByText("mystery")).toBeInTheDocument();
		expect(screen.getByText("octo@example.test")).toBeInTheDocument();
		expect(screen.getByText("G User")).toBeInTheDocument();
		expect(screen.getByText("mystery-subject")).toBeInTheDocument();

		const images = container.querySelectorAll("img");
		expect(images).toHaveLength(3);
		expect(images[0]).toHaveAttribute(
			"src",
			"https://cdn.example.test/github.svg",
		);
		expect(images[1]).toHaveAttribute(
			"src",
			"/static/external-auth/google-logo.svg",
		);
		expect(images[2]).toHaveAttribute(
			"src",
			"/static/external-auth/default-logo.svg",
		);
		for (const image of images) {
			expect(image).toHaveAttribute("alt", "");
		}
		expect(screen.getByText("3 entries · Page 1 / 1")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Previous page" }),
		).toBeDisabled();
		expect(screen.getByRole("button", { name: "Next page" })).toBeDisabled();
	});

	it("normalizes provider icon URLs and falls back to the kind icon on image error", async () => {
		const unsafe = link({
			id: 1,
			provider_display_name: "Unsafe",
			provider_icon_url: "javascript:alert(1)",
			provider_kind: "github",
		});
		const broken = link({
			id: 2,
			provider_display_name: "Broken",
			provider_icon_url: "https://cdn.example.test/broken.svg",
			provider_kind: "google",
		});
		externalAuthServiceMock.listLinksPage.mockResolvedValueOnce(
			linkPage([unsafe, broken]),
		);

		const { container } = render(<ExternalAuthLinksSection />);

		expect(await screen.findByText("Unsafe")).toBeInTheDocument();
		const images = container.querySelectorAll("img");
		expect(images).toHaveLength(2);
		expect(images[0]).toHaveAttribute(
			"src",
			"/static/external-auth/github-logo.svg",
		);
		expect(images[1]).toHaveAttribute(
			"src",
			"https://cdn.example.test/broken.svg",
		);

		const brokenImage = images[1] as HTMLImageElement;
		fireEvent.error(brokenImage);
		expect(brokenImage.getAttribute("src")).toBe(
			"/static/external-auth/google-logo.svg",
		);
		fireEvent.error(brokenImage);
		expect(brokenImage.getAttribute("src")).toBe(
			"/static/external-auth/google-logo.svg",
		);
	});

	it("unlinks an identity with per-row busy state and reloads the list", async () => {
		const github = link({ id: 1, provider_display_name: "GitHub" });
		const google = link({
			id: 2,
			provider_display_name: "Google",
			provider_kind: "google",
		});
		const deletion = deferred<undefined>();
		externalAuthServiceMock.listLinksPage
			.mockResolvedValueOnce(linkPage([github, google]))
			.mockResolvedValueOnce(linkPage([google]));
		externalAuthServiceMock.deleteLink.mockReturnValueOnce(deletion.promise);

		render(<ExternalAuthLinksSection />);

		expect(await screen.findByText("GitHub")).toBeInTheDocument();
		const buttons = screen.getAllByRole("button", { name: "Unlink" });
		expect(buttons).toHaveLength(2);
		const [githubButton, googleButton] = buttons;

		fireEvent.click(githubButton);
		await waitFor(() =>
			expect(externalAuthServiceMock.deleteLink).toHaveBeenCalledWith(1),
		);
		expect(githubButton).toBeDisabled();
		expect(githubButton.querySelectorAll(".animate-spin")).toHaveLength(1);
		expect(googleButton).toBeEnabled();
		fireEvent.click(githubButton);
		expect(externalAuthServiceMock.deleteLink).toHaveBeenCalledTimes(1);

		await act(async () => {
			deletion.resolve(undefined);
		});

		await waitFor(() =>
			expect(externalAuthServiceMock.listLinksPage).toHaveBeenCalledTimes(2),
		);
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"External auth identity unlinked",
			),
		);
		expect(toastMock.error).not.toHaveBeenCalled();
		await waitFor(() =>
			expect(screen.queryByText("GitHub")).not.toBeInTheDocument(),
		);
		expect(screen.getByText("Google")).toBeInTheDocument();
		expect(screen.getAllByRole("button", { name: "Unlink" })).toHaveLength(1);
	});

	it("keeps the identity and re-enables the button when unlinking fails", async () => {
		externalAuthServiceMock.listLinksPage.mockResolvedValueOnce(
			linkPage([link({ id: 1 })]),
		);
		externalAuthServiceMock.deleteLink.mockRejectedValueOnce(
			new Error("cannot unlink last identity"),
		);

		render(<ExternalAuthLinksSection />);

		expect(await screen.findByText("GitHub")).toBeInTheDocument();
		const button = screen.getByRole("button", { name: "Unlink" });
		fireEvent.click(button);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"cannot unlink last identity",
			),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
		await waitFor(() => expect(button).toBeEnabled());
		expect(button.querySelectorAll(".animate-spin")).toHaveLength(0);
		expect(screen.getByText("GitHub")).toBeInTheDocument();
		expect(externalAuthServiceMock.listLinksPage).toHaveBeenCalledTimes(1);
	});

	it("paginates links with the fixed page size and cursor parameters", async () => {
		const firstPage = linkPage(
			[link({ id: 1, provider_display_name: "First" })],
			{
				total: 30,
				next_cursor: { id: 1, value: "2026-06-18T00:00:00.000Z" },
			},
		);
		const secondPage = linkPage(
			[link({ id: 2, provider_display_name: "Second" })],
			{ total: 30, next_cursor: null },
		);
		externalAuthServiceMock.listLinksPage
			.mockResolvedValueOnce(firstPage)
			.mockResolvedValueOnce(secondPage)
			.mockResolvedValueOnce(firstPage);

		render(<ExternalAuthLinksSection />);

		expect(await screen.findByText("First")).toBeInTheDocument();
		expect(externalAuthServiceMock.listLinksPage).toHaveBeenNthCalledWith(
			1,
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);
		expect(screen.getByText("30 entries · Page 1 / 2")).toBeInTheDocument();
		expect(
			screen.queryByRole("combobox", { name: "Page size" }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Previous page" }),
		).toBeDisabled();
		const next = screen.getByRole("button", { name: "Next page" });
		expect(next).toBeEnabled();

		fireEvent.click(next);
		expect(await screen.findByText("Second")).toBeInTheDocument();
		expect(externalAuthServiceMock.listLinksPage).toHaveBeenNthCalledWith(
			2,
			{
				limit: 20,
				after_created_at: "2026-06-18T00:00:00.000Z",
				after_id: 1,
			},
			expect.any(AbortSignal),
		);
		expect(screen.getByText("30 entries · Page 2 / 2")).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Next page" })).toBeDisabled();
		const previous = screen.getByRole("button", { name: "Previous page" });
		expect(previous).toBeEnabled();

		fireEvent.click(previous);
		expect(await screen.findByText("First")).toBeInTheDocument();
		expect(externalAuthServiceMock.listLinksPage).toHaveBeenNthCalledWith(
			3,
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);
		expect(screen.getByText("30 entries · Page 1 / 2")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Previous page" }),
		).toBeDisabled();
	});
});
