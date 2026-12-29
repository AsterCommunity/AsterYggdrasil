import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes, useNavigate } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { createAdminUser, createAdminUserPage } from "@/test/fixtures";
import AdminUsersPage from "./AdminUsersPage";

const adminUserServiceMock = vi.hoisted(() => ({
	create: vi.fn(),
	createInvitation: vi.fn(),
	list: vi.fn(),
	revokeSessions: vi.fn(),
}));

vi.mock("@/services/adminService", () => ({
	adminUserService: adminUserServiceMock,
}));

vi.mock("sonner", () => ({
	toast: {
		error: vi.fn(),
		success: vi.fn(),
	},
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
});
