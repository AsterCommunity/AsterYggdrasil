import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { handleApiError } from "@/hooks/useApiError";
import { cn } from "@/lib/utils";
import {
	getPasskeyCredential,
	isWebAuthnSupported,
	WebAuthnCancelledError,
	WebAuthnUnsupportedError,
} from "@/lib/webauthn";
import { loginPathWithReturn } from "@/router/routePaths";
import { authService } from "@/services/authService";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";

type ReverifyDialogProps = {
	open: boolean;
	onVerified: () => void;
	onCancel: () => void;
};

/**
 * "Confirm it's you": proves the signed-in user is present again, with the
 * password or a passkey, without signing out. The form mounts only while the
 * dialog is open, so every opening starts empty.
 */
export function ReverifyDialog({
	open,
	onVerified,
	onCancel,
}: ReverifyDialogProps) {
	const { t } = useTranslation();

	return (
		<Dialog
			open={open}
			onOpenChange={(next) => {
				if (!next) onCancel();
			}}
		>
			<DialogContent className="sm:max-w-md">
				<DialogHeader>
					<DialogTitle>{t("reverify.title")}</DialogTitle>
					<DialogDescription>{t("reverify.description")}</DialogDescription>
				</DialogHeader>
				<ReverifyForm onVerified={onVerified} onCancel={onCancel} />
			</DialogContent>
		</Dialog>
	);
}

type Busy = "none" | "password" | "passkey";

/** Why the last confirmation was refused, shown under the password field. */
type Refusal =
	| { kind: "none" }
	| { kind: "failed" }
	| { kind: "rateLimited"; seconds: number | undefined };

const NO_REFUSAL: Refusal = { kind: "none" };

function ReverifyForm({
	onVerified,
	onCancel,
}: Omit<ReverifyDialogProps, "open">) {
	const { t } = useTranslation();
	const location = useLocation();
	const navigate = useNavigate();
	const clear = useAuthStore((state) => state.clear);
	const [password, setPassword] = useState("");
	const [refusal, setRefusal] = useState<Refusal>(NO_REFUSAL);
	const [busy, setBusy] = useState<Busy>("none");
	const [hasPasskey, setHasPasskey] = useState(false);
	const passkeySupported = isWebAuthnSupported();

	useEffect(() => {
		if (!passkeySupported) return;
		const controller = new AbortController();
		authService
			.listPasskeys({ signal: controller.signal })
			.then((passkeys) => {
				if (!controller.signal.aborted) setHasPasskey(passkeys.length > 0);
			})
			// Without the list the password still works; the passkey button stays hidden.
			.catch(() => undefined);
		return () => controller.abort();
	}, [passkeySupported]);

	/**
	 * Re-reads `/auth/me` for the window the confirmation renewed, then hands
	 * over. A failed read only leaves the old window: the operation still judges
	 * it, and the fallback asks again if needed.
	 */
	async function verified() {
		await authService.me({ force: true }).catch(() => undefined);
		onVerified();
	}

	/** Handles a refused confirmation; `true` when the error was handled. */
	function refused(error: unknown) {
		if (!(error instanceof ApiError)) return false;
		if (error.code === "auth.sign_in_again") {
			toast.error(t("reverify.sessionEnded"));
			clear();
			onCancel();
			navigate(loginPathWithReturn(`${location.pathname}${location.search}`), {
				replace: true,
			});
			return true;
		}
		if (error.code === "auth.credentials_failed") {
			setRefusal({ kind: "failed" });
			return true;
		}
		if (error.code === "rate_limited") {
			setRefusal({ kind: "rateLimited", seconds: error.retryAfterSeconds });
			return true;
		}
		return false;
	}

	async function confirmWithPassword(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (password.length === 0) return;
		setBusy("password");
		setRefusal(NO_REFUSAL);
		try {
			await authService.reverify(password);
			await verified();
		} catch (error) {
			if (!refused(error)) handleApiError(error);
		} finally {
			setBusy("none");
		}
	}

	async function confirmWithPasskey() {
		setBusy("passkey");
		setRefusal(NO_REFUSAL);
		try {
			const start = await authService.startPasskeyReverify();
			const credential = await getPasskeyCredential(start.public_key);
			await authService.finishPasskeyReverify(start.flow_id, credential);
			await verified();
		} catch (error) {
			if (error instanceof WebAuthnUnsupportedError) {
				toast.error(t("login.passkeyUnsupported"));
			} else if (error instanceof WebAuthnCancelledError) {
				toast.error(t("login.passkeyCancelled"));
			} else if (!refused(error)) {
				handleApiError(error);
			}
		} finally {
			setBusy("none");
		}
	}

	const refusalText =
		refusal.kind === "failed"
			? t("reverify.failed")
			: refusal.kind === "rateLimited"
				? refusal.seconds === undefined
					? t("reverify.rateLimited")
					: t("reverify.rateLimitedFor", { seconds: refusal.seconds })
				: null;

	return (
		<form className="grid gap-4" onSubmit={confirmWithPassword}>
			<div className="grid gap-2">
				<label
					htmlFor="reverify-password"
					className="text-xs font-medium text-muted-foreground"
				>
					{t("reverify.password")}
				</label>
				<Input
					id="reverify-password"
					type="password"
					value={password}
					onChange={(event) => {
						setPassword(event.currentTarget.value);
						setRefusal(NO_REFUSAL);
					}}
					autoComplete="current-password"
					autoFocus
					aria-invalid={refusal.kind === "failed"}
					aria-describedby={refusalText ? "reverify-error" : undefined}
				/>
				{refusalText ? (
					<p
						id="reverify-error"
						role="alert"
						className="text-xs leading-5 text-destructive"
					>
						{refusalText}
					</p>
				) : null}
			</div>
			{hasPasskey ? (
				<Button
					type="button"
					variant="outline"
					disabled={busy !== "none"}
					onClick={() => void confirmWithPasskey()}
				>
					<Icon
						name={busy === "passkey" ? "Spinner" : "Key"}
						className={cn("mr-2 size-4", busy === "passkey" && "animate-spin")}
					/>
					{t("reverify.usePasskey")}
				</Button>
			) : null}
			<DialogFooter>
				<Button type="button" variant="outline" onClick={onCancel}>
					{t("reverify.cancel")}
				</Button>
				<Button
					type="submit"
					disabled={busy !== "none" || password.length === 0}
				>
					<Icon
						name={busy === "password" ? "Spinner" : "Shield"}
						className={cn("mr-2 size-4", busy === "password" && "animate-spin")}
					/>
					{t("reverify.confirm")}
				</Button>
			</DialogFooter>
		</form>
	);
}
