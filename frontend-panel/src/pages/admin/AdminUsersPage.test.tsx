import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes, useNavigate } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { setAuthenticatedUser } from "@/test/authState";
import { deferred } from "@/test/deferred";
import {
	createAdminInvitation,
	createAdminUser,
	createAdminUserPage,
	createAuthUser,
} from "@/test/fixtures";
import AdminUsersPage from "./AdminUsersPage";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const adminUserServiceMock = vi.hoisted(() => ({
	create: vi.fn(),
	createInvitation: vi.fn(),
	delete: vi.fn(),
	list: vi.fn(),
	revokeSessions: vi.fn(),
}));

vi.mock("@/services/adminService", () => ({
	adminUserService: adminUserServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

const createdUser = createAdminUser({
	id: 7,
	username: "alex-1",
	must_change_password: true,
	email_verified_at: null,
});

// Simulates an in-app link or back/forward navigation: the URL keyword
// changes without the page authoring it, which is exactly the case the
// keyword draft state must lose to.
function ExternalNavigateProbe() {
	const navigate = useNavigate();
	return (
		<button
			type="button"
			onClick={() => navigate("/app/admin/users?keyword=external")}
		>
			navigate external
		</button>
	);
}

function renderPage(options?: {
	initialEntries?: string[];
	withExternalNavigateProbe?: boolean;
}) {
	const { initialEntries = ["/app/admin/users"], withExternalNavigateProbe } =
		options ?? {};
	return render(
		<MemoryRouter initialEntries={initialEntries}>
			{withExternalNavigateProbe ? <ExternalNavigateProbe /> : null}
			<Routes>
				<Route path="/app/admin/users" element={<AdminUsersPage />} />
				<Route
					path="/app/admin/users/invitations"
					element={<div>invitations</div>}
				/>
				<Route path="/app/admin/users/:id" element={<div>user detail</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

describe("AdminUsersPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminUserServiceMock.list.mockResolvedValue(createAdminUserPage());
		adminUserServiceMock.create.mockResolvedValue({
			generated_password: "TempPass-123456789!",
			user: createdUser,
		});
	});

	it("shows the generated temporary password returned by user creation", async () => {
		renderPage();

		fireEvent.click(await screen.findByRole("button", { name: "Add user" }));
		fireEvent.change(screen.getByLabelText(/^Username/), {
			target: { value: "alex-1" },
		});
		fireEvent.change(screen.getByLabelText(/^Email/), {
			target: { value: "alex@example.com" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Create" }));

		await waitFor(() =>
			expect(adminUserServiceMock.create).toHaveBeenCalledWith({
				email: "alex@example.com",
				password: null,
				must_change_password: false,
				role: "user",
				status: "active",
				username: "alex-1",
			}),
		);
		expect(
			await screen.findByText("Temporary password shown once"),
		).toBeInTheDocument();
		expect(screen.getByDisplayValue("TempPass-123456789!")).toBeInTheDocument();
	});

	it("shows invitation records as a users section link", async () => {
		renderPage();

		expect(
			await screen.findByRole("link", { name: /Invitation records/ }),
		).toHaveAttribute("href", "/app/admin/users/invitations");
	});

	it("adopts a restored URL keyword as the always-visible filter on mount", async () => {
		renderPage({ initialEntries: ["/app/admin/users?keyword=deep-link"] });

		// The search field stays visible; a restored keyword shows as a count
		// badge on the filter trigger.
		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		expect(input).toHaveValue("deep-link");
		expect(screen.getByRole("button", { name: /^Filters/ })).toHaveTextContent(
			"1",
		);
		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "deep-link" }),
				expect.any(AbortSignal),
			);
		});
	});

	it("pushes a restored URL standing into the listing on mount", async () => {
		renderPage({ initialEntries: ["/app/admin/users?standing=proven"] });

		expect(screen.getByRole("button", { name: /^Filters/ })).toHaveTextContent(
			"1",
		);
		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ standing: "proven" }),
				expect.any(AbortSignal),
			);
		});
	});

	it("commits a standing choice to the listing from the filter popover", async () => {
		renderPage();

		// Base UI's SelectItem commits only a pointer-down-backed click (its
		// guard for drags started outside the listbox), so the pick is a
		// pointerDown followed by a click.
		const choose = async (name: string) => {
			fireEvent.click(screen.getByRole("combobox", { name: "Email standing" }));
			const option = await screen.findByRole("option", { name });
			fireEvent.pointerDown(option);
			fireEvent.click(option);
		};
		fireEvent.click(await screen.findByRole("button", { name: "Filters" }));

		await choose("Email confirmed");
		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ standing: "proven" }),
				expect.any(AbortSignal),
			);
		});

		// An unverified pick selects the awaiting-activation standing.
		await choose("Awaiting activation");
		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ standing: "awaiting_activation" }),
				expect.any(AbortSignal),
			);
		});
	});

	it("commits typed keywords to the URL after the debounce", async () => {
		renderPage();

		expect(
			await screen.findByRole("button", { name: "Filters" }),
		).toBeInTheDocument();
		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		fireEvent.change(input, { target: { value: "typed" } });

		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "typed" }),
				expect.any(AbortSignal),
			);
		});
		expect(input).toHaveValue("typed");
	});

	it("retires the user draft when navigation changes the URL keyword", async () => {
		renderPage({ withExternalNavigateProbe: true });

		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		fireEvent.change(input, { target: { value: "stale" } });
		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "stale" }),
				expect.any(AbortSignal),
			);
		});

		fireEvent.click(screen.getByRole("button", { name: "navigate external" }));

		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "external" }),
				expect.any(AbortSignal),
			);
		});
		expect(input).toHaveValue("external");
	});

	it("lets external navigation win over a debounce that has not settled yet", async () => {
		renderPage({ withExternalNavigateProbe: true });

		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		fireEvent.change(input, { target: { value: "stale" } });
		// Navigate before the 250ms debounce settles: the stale pre-
		// navigation debounce value must never reach the URL.
		fireEvent.click(screen.getByRole("button", { name: "navigate external" }));

		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "external" }),
				expect.any(AbortSignal),
			);
		});
		// Let the debounce window fully elapse before judging: a regression
		// that re-submits the stale value after the navigation must be
		// observable here.
		await act(async () => {
			await new Promise((resolve) => setTimeout(resolve, 300));
		});
		expect(input).toHaveValue("external");
		// The only empty-keyword load is the initial mount; the unsettled
		// "stale" debounce value must never reach the list.
		const keywordCalls = adminUserServiceMock.list.mock.calls.map(
			(call) => (call[0] as { keyword: string }).keyword,
		);
		expect(keywordCalls.filter((k) => k === "" || k === "stale")).toHaveLength(
			1,
		);
	});

	it("keeps the raw draft when a trailing-space commit serializes trimmed", async () => {
		renderPage();

		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		fireEvent.change(input, { target: { value: "alice " } });

		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "alice" }),
				expect.any(AbortSignal),
			);
		});
		// The URL keyword serializes trimmed, but the commit must not be
		// mistaken for an external navigation: the raw draft survives with
		// its trailing space and exactly one load follows the commit.
		expect(input).toHaveValue("alice ");
		const keywordCalls = adminUserServiceMock.list.mock.calls.map(
			(call) => (call[0] as { keyword: string }).keyword,
		);
		expect(keywordCalls).toEqual(["", "alice"]);
	});

	it("does not re-submit a trim-equal settled draft over an external navigation", async () => {
		renderPage({
			initialEntries: ["/app/admin/users?keyword=alice"],
			withExternalNavigateProbe: true,
		});

		// A restored keyword shows as a count badge on the filter trigger.
		expect(screen.getByRole("button", { name: /^Filters/ })).toHaveTextContent(
			"1",
		);
		const input = await screen.findByPlaceholderText(
			"Search username or email",
		);
		// The draft settles to a value whose trim equals the committed
		// keyword, so the commit guard keeps it unsubmitted and
		// lastSubmitted stays null.
		fireEvent.change(input, { target: { value: "alice " } });
		await act(async () => {
			await new Promise((resolve) => setTimeout(resolve, 300));
		});
		expect(input).toHaveValue("alice ");

		fireEvent.click(screen.getByRole("button", { name: "navigate external" }));

		await waitFor(() => {
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ keyword: "external" }),
				expect.any(AbortSignal),
			);
		});
		expect(input).toHaveValue("external");
		// The only "alice" load is the initial mount; the settled-but-
		// uncommitted draft must not push it back over the navigation.
		const keywordCalls = adminUserServiceMock.list.mock.calls.map(
			(call) => (call[0] as { keyword: string }).keyword,
		);
		expect(keywordCalls.filter((k) => k === "alice")).toHaveLength(1);
	});

	describe("list edge states and filters", () => {
		it("shows the empty state when no users exist", async () => {
			adminUserServiceMock.list.mockResolvedValue(createAdminUserPage([]));

			renderPage();

			expect(await screen.findByText("No users")).toBeInTheDocument();
			expect(
				screen.getByText(
					"Created or invited accounts will be listed after they exist.",
				),
			).toBeInTheDocument();
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				{
					after_created_at: undefined,
					after_id: undefined,
					keyword: "",
					limit: 20,
					role: undefined,
					standing: undefined,
					status: undefined,
				},
				expect.any(AbortSignal),
			);
		});

		it("shows the filtered empty state when a restored filter matches nothing", async () => {
			adminUserServiceMock.list.mockResolvedValue(createAdminUserPage([]));

			renderPage({ initialEntries: ["/app/admin/users?status=disabled"] });

			expect(await screen.findByText("No matching users")).toBeInTheDocument();
			expect(
				screen.getByText(
					"Adjust the keyword, role, status, or standing filters and search again.",
				),
			).toBeInTheDocument();
			expect(adminUserServiceMock.list).toHaveBeenCalledWith(
				expect.objectContaining({ status: "disabled" }),
				expect.any(AbortSignal),
			);
			expect(
				screen.getByRole("button", { name: /^Filters/ }),
			).toHaveTextContent("1");
		});

		it("surfaces list errors and refreshes back into the loaded list", async () => {
			adminUserServiceMock.list.mockRejectedValueOnce(
				new Error("list exploded"),
			);

			renderPage();

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("list exploded");
			});
			expect(await screen.findByText("No users")).toBeInTheDocument();

			adminUserServiceMock.list.mockResolvedValueOnce(
				createAdminUserPage([createAdminUser({ id: 7, username: "alex" })]),
			);
			fireEvent.click(screen.getByRole("button", { name: "Refresh" }));

			expect(await screen.findByText("alex")).toBeInTheDocument();
			expect(adminUserServiceMock.list).toHaveBeenCalledTimes(2);
		});

		it("selects role and status filters, clears them, and changes the page size", async () => {
			adminUserServiceMock.list.mockResolvedValue(
				createAdminUserPage([createAdminUser({ id: 7, username: "alex" })]),
			);

			renderPage();
			await screen.findByText("alex");

			const choose = async (comboboxName: string, optionName: string) => {
				fireEvent.click(screen.getByRole("combobox", { name: comboboxName }));
				const option = await screen.findByRole("option", { name: optionName });
				fireEvent.pointerDown(option);
				fireEvent.click(option);
			};

			fireEvent.click(screen.getByRole("button", { name: /^Filters/ }));
			await choose("Role", "Admin");
			await waitFor(() => {
				expect(adminUserServiceMock.list).toHaveBeenLastCalledWith(
					expect.objectContaining({ role: "admin" }),
					expect.any(AbortSignal),
				);
			});

			await choose("Status", "Disabled");
			await waitFor(() => {
				expect(adminUserServiceMock.list).toHaveBeenLastCalledWith(
					expect.objectContaining({ role: "admin", status: "disabled" }),
					expect.any(AbortSignal),
				);
			});
			expect(
				screen.getByRole("button", { name: /^Filters/ }),
			).toHaveTextContent("2");

			fireEvent.click(screen.getByRole("button", { name: "Clear" }));
			await waitFor(() => {
				expect(adminUserServiceMock.list).toHaveBeenLastCalledWith(
					expect.objectContaining({
						keyword: "",
						role: undefined,
						standing: undefined,
						status: undefined,
					}),
					expect.any(AbortSignal),
				);
			});

			await choose("Page size", "50 / page");
			await waitFor(() => {
				expect(adminUserServiceMock.list).toHaveBeenLastCalledWith(
					expect.objectContaining({ limit: 50 }),
					expect.any(AbortSignal),
				);
			});
		});

		it("navigates to the user detail page when a row is activated", async () => {
			adminUserServiceMock.list.mockResolvedValue(
				createAdminUserPage([createAdminUser({ id: 7, username: "alex" })]),
			);

			renderPage();
			const row = (await screen.findByText("alex")).closest(
				"tr",
			) as HTMLElement;
			fireEvent.click(row);

			expect(await screen.findByText("user detail")).toBeInTheDocument();
		});
	});

	describe("row actions and permissions", () => {
		const alice = createAdminUser({
			id: 7,
			username: "alex",
			email: "alex@example.com",
		});

		it("cancels deletion without calling the service, then deletes after confirmation", async () => {
			setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
			adminUserServiceMock.list
				.mockResolvedValueOnce(createAdminUserPage([alice]))
				.mockResolvedValueOnce(createAdminUserPage([]));
			adminUserServiceMock.delete.mockResolvedValue(undefined);

			renderPage();
			const row = (await screen.findByText("alex")).closest(
				"tr",
			) as HTMLElement;

			fireEvent.click(within(row).getByRole("button", { name: "Delete user" }));
			let dialog = openDialog();
			expect(within(dialog).getByText("Delete alex?")).toBeInTheDocument();
			fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
			await waitFor(() => {
				expect(openDialogs()).toHaveLength(0);
			});
			expect(adminUserServiceMock.delete).not.toHaveBeenCalled();

			fireEvent.click(within(row).getByRole("button", { name: "Delete user" }));
			dialog = openDialog();
			fireEvent.click(
				within(dialog).getByRole("button", { name: "Delete user" }),
			);

			await waitFor(() => {
				expect(adminUserServiceMock.delete).toHaveBeenCalledWith(7);
			});
			await waitFor(() => {
				expect(toastMock.success).toHaveBeenCalledWith("User deleted");
			});
			expect(await screen.findByText("No users")).toBeInTheDocument();
			expect(adminUserServiceMock.list).toHaveBeenCalledTimes(2);
		});

		it("surfaces deletion failures without reloading the list", async () => {
			setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
			adminUserServiceMock.list.mockResolvedValue(createAdminUserPage([alice]));
			adminUserServiceMock.delete.mockRejectedValueOnce(
				new Error("delete exploded"),
			);

			renderPage();
			const row = (await screen.findByText("alex")).closest(
				"tr",
			) as HTMLElement;
			fireEvent.click(within(row).getByRole("button", { name: "Delete user" }));
			fireEvent.click(
				within(openDialog()).getByRole("button", { name: "Delete user" }),
			);

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("delete exploded");
			});
			expect(adminUserServiceMock.list).toHaveBeenCalledTimes(1);
			await waitFor(() => {
				expect(openDialogs()).toHaveLength(0);
			});
		});

		it("reloads without deleting the initial admin account", async () => {
			setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
			adminUserServiceMock.list.mockResolvedValue(
				createAdminUserPage([
					createAdminUser({ id: 1, role: "admin", username: "root" }),
				]),
			);

			renderPage();
			const row = (await screen.findByText("root")).closest(
				"tr",
			) as HTMLElement;
			fireEvent.click(within(row).getByRole("button", { name: "Delete user" }));
			fireEvent.click(
				within(openDialog()).getByRole("button", { name: "Delete user" }),
			);

			await waitFor(() => {
				expect(adminUserServiceMock.list).toHaveBeenCalledTimes(2);
			});
			expect(adminUserServiceMock.delete).not.toHaveBeenCalled();
			expect(toastMock.success).not.toHaveBeenCalled();
		});

		it("revokes sessions after confirmation and reports failures", async () => {
			setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
			adminUserServiceMock.list.mockResolvedValue(createAdminUserPage([alice]));
			adminUserServiceMock.revokeSessions.mockResolvedValueOnce({
				message: "done",
			});

			renderPage();
			const row = (await screen.findByText("alex")).closest(
				"tr",
			) as HTMLElement;
			fireEvent.click(
				within(row).getByRole("button", { name: "Revoke sessions" }),
			);
			let dialog = openDialog();
			expect(
				within(dialog).getByText("Revoke all sessions for alex?"),
			).toBeInTheDocument();
			fireEvent.click(
				within(dialog).getByRole("button", { name: "Revoke sessions" }),
			);

			await waitFor(() => {
				expect(adminUserServiceMock.revokeSessions).toHaveBeenCalledWith(7);
			});
			await waitFor(() => {
				expect(toastMock.success).toHaveBeenCalledWith(
					"Every session of the user ended",
				);
			});

			adminUserServiceMock.revokeSessions.mockRejectedValueOnce(
				new Error("revoke exploded"),
			);
			fireEvent.click(
				within(row).getByRole("button", { name: "Revoke sessions" }),
			);
			dialog = openDialog();
			fireEvent.click(
				within(dialog).getByRole("button", { name: "Revoke sessions" }),
			);
			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("revoke exploded");
			});
		});

		it("disables destructive row actions for an operator on an administrator", async () => {
			setAuthenticatedUser(createAuthUser({ id: 9, role: "operator" }));
			adminUserServiceMock.list.mockResolvedValue(
				createAdminUserPage([
					createAdminUser({ id: 1, role: "admin", username: "root" }),
					createAdminUser({ id: 7, role: "user", username: "alex" }),
				]),
			);

			renderPage();
			const rootRow = (await screen.findByText("root")).closest(
				"tr",
			) as HTMLElement;
			const alexRow = screen.getByText("alex").closest("tr") as HTMLElement;

			expect(
				within(rootRow).getByRole("button", { name: "Delete user" }),
			).toBeDisabled();
			expect(
				within(rootRow).getByRole("button", { name: "Revoke sessions" }),
			).toBeDisabled();
			expect(
				within(alexRow).getByRole("button", { name: "Delete user" }),
			).toBeEnabled();
			expect(
				within(alexRow).getByRole("button", { name: "Revoke sessions" }),
			).toBeEnabled();
		});
	});

	describe("dialogs", () => {
		it("validates, sends, and closes the invitation dialog", async () => {
			useFrontendConfigStore.setState({ mailLinksAvailable: true });
			adminUserServiceMock.createInvitation.mockResolvedValueOnce(
				createAdminInvitation({ email: "new@example.com", id: 43 }),
			);

			renderPage();
			fireEvent.click(
				await screen.findByRole("button", { name: "Invite user" }),
			);
			let dialog = openDialog();
			const input = within(dialog).getByLabelText("Invited email");

			const form = input.closest("form");
			expect(form).not.toBeNull();
			fireEvent.change(input, { target: { value: "not-an-email" } });
			fireEvent.submit(form as HTMLFormElement);
			expect(
				await within(dialog).findByText("Enter a valid email address."),
			).toBeInTheDocument();
			expect(adminUserServiceMock.createInvitation).not.toHaveBeenCalled();

			fireEvent.change(input, { target: { value: "  new@example.com  " } });
			fireEvent.submit(form as HTMLFormElement);
			await waitFor(() => {
				expect(adminUserServiceMock.createInvitation).toHaveBeenCalledWith({
					email: "new@example.com",
				});
			});
			expect(
				await within(dialog).findByText("Invitation created"),
			).toBeInTheDocument();
			expect(
				within(dialog).getByText("Its link was mailed to new@example.com."),
			).toBeInTheDocument();
			expect(toastMock.success).toHaveBeenCalledWith("Invitation created");

			fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
			await waitFor(() => {
				expect(openDialogs()).toHaveLength(0);
			});

			fireEvent.click(
				screen.getAllByRole("button", { name: "Invite user" })[0],
			);
			dialog = openDialog();
			expect(within(dialog).getByLabelText("Invited email")).toHaveValue("");
		});

		it("keeps the invitation dialog open and disables closing while sending", async () => {
			useFrontendConfigStore.setState({ mailLinksAvailable: true });
			const pending = deferred<ReturnType<typeof createAdminInvitation>>();
			adminUserServiceMock.createInvitation.mockReturnValueOnce(
				pending.promise,
			);

			renderPage();
			fireEvent.click(
				await screen.findByRole("button", { name: "Invite user" }),
			);
			const dialog = openDialog();
			fireEvent.change(within(dialog).getByLabelText("Invited email"), {
				target: { value: "wait@example.com" },
			});
			fireEvent.click(
				within(dialog).getByRole("button", { name: "Send invitation" }),
			);
			await waitFor(() => {
				expect(
					within(dialog).getByRole("button", { name: "Cancel" }),
				).toBeDisabled();
			});
			expect(
				within(dialog).getByRole("button", { name: "Send invitation" }),
			).toBeDisabled();

			await act(async () => {
				pending.resolve(
					createAdminInvitation({ email: "wait@example.com", id: 44 }),
				);
				await pending.promise;
			});
			expect(
				await within(dialog).findByText("Invitation created"),
			).toBeInTheDocument();
		});

		it("keeps the create dialog open and surfaces create failures", async () => {
			setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
			adminUserServiceMock.create.mockRejectedValueOnce(
				new Error("create exploded"),
			);

			renderPage();
			fireEvent.click(await screen.findByRole("button", { name: "Add user" }));
			let dialog = openDialog();
			fireEvent.change(within(dialog).getByLabelText(/^Username/), {
				target: { value: "new-user" },
			});
			fireEvent.change(within(dialog).getByLabelText(/^Email/), {
				target: { value: "new@example.com" },
			});
			fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

			await waitFor(() => {
				expect(toastMock.error).toHaveBeenCalledWith("create exploded");
			});
			expect(openDialogs()).toHaveLength(1);

			fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
			await waitFor(() => {
				expect(openDialogs()).toHaveLength(0);
			});

			adminUserServiceMock.create.mockResolvedValueOnce({
				generated_password: "pw-test-123",
				user: createdUser,
			});
			fireEvent.click(screen.getByRole("button", { name: "Add user" }));
			dialog = openDialog();
			fireEvent.change(within(dialog).getByLabelText(/^Username/), {
				target: { value: "alex-1" },
			});
			fireEvent.change(within(dialog).getByLabelText(/^Email/), {
				target: { value: "alex@example.com" },
			});
			fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

			await screen.findByText("Temporary password shown once");
			const writeText = vi.fn().mockResolvedValue(undefined);
			Object.defineProperty(navigator, "clipboard", {
				configurable: true,
				value: { writeText },
			});
			fireEvent.click(
				screen.getByRole("button", { name: "Copy temporary password" }),
			);
			await waitFor(() => {
				expect(writeText).toHaveBeenCalledWith("pw-test-123");
			});
			await waitFor(() => {
				expect(toastMock.success).toHaveBeenCalledWith("Copied");
			});
			Object.defineProperty(navigator, "clipboard", {
				configurable: true,
				value: undefined,
			});
		});
	});
});

function openDialogs() {
	return screen
		.queryAllByRole("dialog", { hidden: true })
		.filter((element) => !element.hasAttribute("hidden"));
}

function openDialog() {
	const dialog = openDialogs().at(-1);
	expect(dialog).toBeDefined();
	return dialog as HTMLElement;
}
