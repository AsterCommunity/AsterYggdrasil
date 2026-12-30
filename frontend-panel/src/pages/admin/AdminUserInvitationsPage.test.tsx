import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { deferred } from "@/test/deferred";
import {
	createAdminInvitation,
	createAdminInvitationPage,
} from "@/test/fixtures";
import type {
	AdminUserInvitationInfo,
	AdminUserInvitationPage,
	CreateUserInvitationRequest,
} from "@/types/api";
import AdminUserInvitationsPage from "./AdminUserInvitationsPage";

const adminUserServiceMock = vi.hoisted(() => ({
	createInvitation: vi.fn(),
	listInvitations: vi.fn(),
	revokeInvitation: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminUserService: {
			...actual.adminUserService,
			...adminUserServiceMock,
		},
	};
});

vi.mock("sonner", () => ({
	toast: toastMock,
}));

function LocationProbe() {
	const location = useLocation();
	return (
		<>
			<div data-testid="location-pathname">{location.pathname}</div>
			<div data-testid="location-search">{location.search}</div>
		</>
	);
}

function renderPage(initialEntry = "/app/admin/users/invitations") {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route
					path="/app/admin/users/invitations"
					element={<AdminUserInvitationsPage />}
				/>
				<Route path="/app/admin/users" element={<div>users list</div>} />
			</Routes>
			<LocationProbe />
		</MemoryRouter>,
	);
}

function openDialogs() {
	return screen
		.queryAllByRole("dialog", { hidden: true })
		.filter((element) => !element.hasAttribute("hidden"));
}

function topDialog() {
	const dialog = openDialogs().at(-1);
	expect(dialog).toBeDefined();
	return dialog as HTMLElement;
}

function openInviteDialog() {
	const buttons = screen.getAllByRole("button", { name: "Invite user" });
	fireEvent.click(buttons[0]);
	return topDialog();
}

function inviteInput(dialog: HTMLElement) {
	return within(dialog).getByLabelText("Invited email") as HTMLInputElement;
}

function submitInviteDialog(dialog: HTMLElement) {
	const form = inviteInput(dialog).closest("form");
	expect(form).not.toBeNull();
	fireEvent.submit(form as HTMLFormElement);
}

describe("AdminUserInvitationsPage", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
		useFrontendConfigStore.setState({ mailLinksAvailable: true });
		adminUserServiceMock.listInvitations.mockResolvedValue(
			createAdminInvitationPage([createAdminInvitation()]),
		);
		adminUserServiceMock.createInvitation.mockImplementation(
			async (data: CreateUserInvitationRequest) =>
				createAdminInvitation({ id: 43, email: data.email }),
		);
		adminUserServiceMock.revokeInvitation.mockImplementation(
			async (id: number) =>
				createAdminInvitation({
					id,
					status: "revoked",
					ended_at: "2026-06-18T01:00:00.000Z",
				}),
		);
	});

	it("shows a loading skeleton and disables refresh while invitations load", async () => {
		const pending = deferred<AdminUserInvitationPage>();
		adminUserServiceMock.listInvitations.mockReturnValueOnce(pending.promise);

		renderPage();

		expect(
			screen.getByRole("heading", { name: "Invitation management" }),
		).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).toBeInTheDocument();
		expect(screen.queryByText("No invitations")).not.toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeDisabled();
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledWith(
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);

		await act(async () => {
			pending.resolve(createAdminInvitationPage([createAdminInvitation()]));
		});

		expect(await screen.findByText("invitee@example.com")).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).not.toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
	});

	it("shows the empty state and opens the invite dialog from it", async () => {
		adminUserServiceMock.listInvitations.mockResolvedValueOnce(
			createAdminInvitationPage([]),
		);

		renderPage();

		expect(await screen.findByText("No invitations")).toBeInTheDocument();
		expect(
			screen.getByText("No user invitations have been created yet."),
		).toBeInTheDocument();
		expect(screen.queryByRole("button", { name: "Next page" })).toBeNull();
		expect(
			screen.queryByRole("combobox", { name: "Page size" }),
		).not.toBeInTheDocument();
		const inviteButtons = screen.getAllByRole("button", {
			name: "Invite user",
		});
		expect(inviteButtons).toHaveLength(2);

		fireEvent.click(inviteButtons[1]);

		const dialog = topDialog();
		expect(within(dialog).getByText("Invite user")).toBeInTheDocument();
		expect(inviteInput(dialog)).toHaveValue("");
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledTimes(1);
	});

	it("reports load failures with a toast and falls back to the empty state", async () => {
		adminUserServiceMock.listInvitations.mockRejectedValueOnce(
			new Error("list failed"),
		);

		renderPage();

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("list failed"),
		);
		expect(await screen.findByText("No invitations")).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
	});

	it("validates the invite email before sending and clears the message on edit", async () => {
		renderPage();
		await screen.findByText("invitee@example.com");

		const dialog = openInviteDialog();
		const input = inviteInput(dialog);

		fireEvent.change(input, { target: { value: "not-an-email" } });
		submitInviteDialog(dialog);
		expect(
			await within(dialog).findByText("Enter a valid email address."),
		).toBeInTheDocument();
		expect(input).toHaveAttribute("aria-invalid", "true");
		expect(adminUserServiceMock.createInvitation).not.toHaveBeenCalled();

		fireEvent.change(input, { target: { value: "   " } });
		submitInviteDialog(dialog);
		expect(
			await within(dialog).findByText("Enter your email address."),
		).toBeInTheDocument();
		expect(adminUserServiceMock.createInvitation).not.toHaveBeenCalled();

		fireEvent.change(input, { target: { value: "valid@example.com" } });
		expect(
			within(dialog).queryByText("Enter your email address."),
		).not.toBeInTheDocument();
		expect(input).toHaveAttribute("aria-invalid", "false");
	});

	it("submits the trimmed email, shows pending state, and refreshes after creation", async () => {
		const created = createAdminInvitation({
			id: 43,
			email: "new@example.com",
		});
		adminUserServiceMock.listInvitations
			.mockResolvedValueOnce(
				createAdminInvitationPage([createAdminInvitation()]),
			)
			.mockResolvedValueOnce(
				createAdminInvitationPage([created, createAdminInvitation()], {
					total: 2,
				}),
			);
		const pending = deferred<AdminUserInvitationInfo>();
		adminUserServiceMock.createInvitation.mockReturnValueOnce(pending.promise);

		renderPage();
		await screen.findByText("invitee@example.com");

		const dialog = openInviteDialog();
		fireEvent.change(inviteInput(dialog), {
			target: { value: "  new@example.com  " },
		});
		submitInviteDialog(dialog);

		await waitFor(() =>
			expect(adminUserServiceMock.createInvitation).toHaveBeenCalledWith({
				email: "new@example.com",
			}),
		);
		expect(
			within(dialog).getByRole("button", { name: "Send invitation" }),
		).toBeDisabled();
		expect(
			within(dialog).getByRole("button", { name: "Cancel" }),
		).toBeDisabled();

		await act(async () => {
			pending.resolve(created);
		});

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("Invitation created"),
		);
		expect(
			within(dialog).getByText("Its link was mailed to new@example.com."),
		).toBeInTheDocument();
		expect(inviteInput(dialog)).toHaveValue("new@example.com");
		await waitFor(() =>
			expect(adminUserServiceMock.listInvitations).toHaveBeenCalledTimes(2),
		);
		expect(adminUserServiceMock.listInvitations).toHaveBeenLastCalledWith(
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);
		await waitFor(() =>
			expect(
				within(dialog).getByRole("button", { name: "Send invitation" }),
			).toBeEnabled(),
		);

		fireEvent.change(inviteInput(dialog), {
			target: { value: "another@example.com" },
		});
		expect(
			within(dialog).queryByText("Its link was mailed to new@example.com."),
		).not.toBeInTheDocument();

		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
		await waitFor(() => expect(openDialogs()).toHaveLength(0));
		await waitFor(() => {
			expect(
				within(screen.getByRole("table")).getByText("new@example.com"),
			).toBeInTheDocument();
		});
		const reopened = openInviteDialog();
		expect(inviteInput(reopened)).toHaveValue("");
	});

	it("keeps the invite dialog open and reports creation failures", async () => {
		adminUserServiceMock.createInvitation.mockRejectedValueOnce(
			new Error("mail not configured"),
		);
		renderPage();
		await screen.findByText("invitee@example.com");

		const dialog = openInviteDialog();
		fireEvent.change(inviteInput(dialog), {
			target: { value: "new@example.com" },
		});
		submitInviteDialog(dialog);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("mail not configured"),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledTimes(1);
		expect(
			within(dialog).queryByText("Invitation created"),
		).not.toBeInTheDocument();
		await waitFor(() =>
			expect(
				within(dialog).getByRole("button", { name: "Send invitation" }),
			).toBeEnabled(),
		);

		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
		await waitFor(() => expect(openDialogs()).toHaveLength(0));

		const reopened = openInviteDialog();
		expect(inviteInput(reopened)).toHaveValue("");
		expect(
			within(reopened).queryByText("Invitation created"),
		).not.toBeInTheDocument();
	});

	it("confirms before revoking and cancel leaves the invitation pending", async () => {
		const target = createAdminInvitation({
			id: 42,
			email: "first@example.com",
		});
		adminUserServiceMock.listInvitations.mockResolvedValueOnce(
			createAdminInvitationPage([target]),
		);
		renderPage();
		await screen.findByText("first@example.com");

		const row = screen.getByText("first@example.com").closest("tr");
		expect(row).not.toBeNull();
		fireEvent.click(
			within(row as HTMLElement).getByRole("button", {
				name: "Revoke invitation",
			}),
		);

		const dialog = topDialog();
		expect(
			within(dialog).getByRole("heading", { name: "Revoke invitation" }),
		).toBeInTheDocument();
		expect(
			within(dialog).getByText(
				"Revoke the pending invitation for first@example.com? The existing link will stop working.",
			),
		).toBeInTheDocument();

		fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
		await waitFor(() => expect(openDialogs()).toHaveLength(0));
		expect(adminUserServiceMock.revokeInvitation).not.toHaveBeenCalled();
		expect(within(row as HTMLElement).getByText("Pending")).toBeInTheDocument();
	});

	it("revokes a pending invitation and updates only that row", async () => {
		const first = createAdminInvitation({
			id: 42,
			email: "first@example.com",
		});
		const second = createAdminInvitation({
			id: 43,
			email: "second@example.com",
		});
		adminUserServiceMock.listInvitations.mockResolvedValueOnce(
			createAdminInvitationPage([first, second], { total: 2 }),
		);
		const pending = deferred<AdminUserInvitationInfo>();
		adminUserServiceMock.revokeInvitation.mockReturnValueOnce(pending.promise);

		renderPage();
		await screen.findByText("first@example.com");

		const firstRow = () =>
			screen.getByText("first@example.com").closest("tr") as HTMLElement;
		const secondRow = () =>
			screen.getByText("second@example.com").closest("tr") as HTMLElement;
		fireEvent.click(
			within(firstRow()).getByRole("button", { name: "Revoke invitation" }),
		);
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("button", { name: "Revoke invitation" }),
		);

		await waitFor(() =>
			expect(adminUserServiceMock.revokeInvitation).toHaveBeenCalledWith(42),
		);
		expect(
			within(firstRow()).getByRole("button", { name: "Revoke invitation" }),
		).toBeDisabled();
		expect(firstRow().querySelectorAll(".animate-spin")).toHaveLength(1);
		expect(
			within(secondRow()).getByRole("button", { name: "Revoke invitation" }),
		).toBeEnabled();

		await act(async () => {
			pending.resolve(
				createAdminInvitation({
					id: 42,
					email: "first@example.com",
					status: "revoked",
					ended_at: "2026-06-18T01:00:00.000Z",
				}),
			);
		});

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("Invitation revoked"),
		);
		await waitFor(() =>
			expect(within(firstRow()).getByText("Revoked")).toBeInTheDocument(),
		);
		expect(
			within(firstRow()).getByRole("button", { name: "Revoke invitation" }),
		).toBeDisabled();
		expect(firstRow().querySelectorAll(".animate-spin")).toHaveLength(0);
		expect(within(secondRow()).getByText("Pending")).toBeInTheDocument();
		expect(
			within(secondRow()).getByRole("button", { name: "Revoke invitation" }),
		).toBeEnabled();
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledTimes(1);
	});

	it("reports revocation failures and restores the row", async () => {
		const target = createAdminInvitation({
			id: 42,
			email: "first@example.com",
		});
		adminUserServiceMock.listInvitations.mockResolvedValueOnce(
			createAdminInvitationPage([target]),
		);
		adminUserServiceMock.revokeInvitation.mockRejectedValueOnce(
			new Error("invitation already accepted"),
		);
		renderPage();
		await screen.findByText("first@example.com");

		const row = () =>
			screen.getByText("first@example.com").closest("tr") as HTMLElement;
		fireEvent.click(
			within(row()).getByRole("button", { name: "Revoke invitation" }),
		);
		const dialog = topDialog();
		fireEvent.click(
			within(dialog).getByRole("button", { name: "Revoke invitation" }),
		);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"invitation already accepted",
			),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
		await waitFor(() =>
			expect(
				within(row()).getByRole("button", { name: "Revoke invitation" }),
			).toBeEnabled(),
		);
		expect(within(row()).getByText("Pending")).toBeInTheDocument();
		expect(row().querySelectorAll(".animate-spin")).toHaveLength(0);
	});

	it("requests pages with the page size and cursor parameters", async () => {
		const cursor = {
			id: 1,
			value: "2026-06-18T00:00:00.000Z",
		};
		const firstPage = createAdminInvitationPage(
			[createAdminInvitation({ id: 1, email: "one@example.com" })],
			{ total: 30, next_cursor: cursor },
		);
		const secondPage = createAdminInvitationPage(
			[createAdminInvitation({ id: 2, email: "two@example.com" })],
			{ total: 30, next_cursor: null },
		);
		adminUserServiceMock.listInvitations
			.mockResolvedValueOnce(firstPage)
			.mockResolvedValueOnce(secondPage)
			.mockResolvedValueOnce(firstPage);

		renderPage();
		await screen.findByText("one@example.com");
		expect(adminUserServiceMock.listInvitations).toHaveBeenNthCalledWith(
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
			screen.getByRole("button", { name: "Previous page" }),
		).toBeDisabled();
		const next = screen.getByRole("button", { name: "Next page" });
		expect(next).toBeEnabled();

		fireEvent.click(next);
		await screen.findByText("two@example.com");
		expect(adminUserServiceMock.listInvitations).toHaveBeenNthCalledWith(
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
		await screen.findByText("one@example.com");
		expect(adminUserServiceMock.listInvitations).toHaveBeenNthCalledWith(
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

	it("applies a supported pageSize URL parameter", async () => {
		renderPage("/app/admin/users/invitations?pageSize=10");

		await screen.findByText("invitee@example.com");
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledWith(
			{
				limit: 10,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);
		expect(
			screen.getByRole("combobox", { name: "Page size" }),
		).toHaveTextContent("10 / page");
		expect(screen.getByTestId("location-search")).toHaveTextContent(
			"?pageSize=10",
		);
	});

	it("normalizes an unsupported pageSize URL parameter back to the default", async () => {
		renderPage("/app/admin/users/invitations?pageSize=999");

		await screen.findByText("invitee@example.com");
		expect(adminUserServiceMock.listInvitations).toHaveBeenCalledWith(
			{
				limit: 20,
				after_created_at: undefined,
				after_id: undefined,
			},
			expect.any(AbortSignal),
		);
		await waitFor(() =>
			expect(screen.getByTestId("location-search")).toBeEmptyDOMElement(),
		);
	});

	it("reloads from the first page when the page size changes", async () => {
		adminUserServiceMock.listInvitations.mockResolvedValue(
			createAdminInvitationPage([createAdminInvitation()], { total: 25 }),
		);
		renderPage();
		await screen.findByText("invitee@example.com");

		const trigger = screen.getByRole("combobox", { name: "Page size" });
		expect(trigger).toHaveTextContent("20 / page");
		fireEvent.click(trigger);
		const option = await screen.findByRole("option", { name: "50 / page" });
		fireEvent.pointerDown(option);
		fireEvent.click(option);

		await waitFor(() =>
			expect(adminUserServiceMock.listInvitations).toHaveBeenLastCalledWith(
				{
					limit: 50,
					after_created_at: undefined,
					after_id: undefined,
				},
				expect.any(AbortSignal),
			),
		);
		expect(screen.getByTestId("location-search")).toHaveTextContent(
			"?pageSize=50",
		);
	});
});
