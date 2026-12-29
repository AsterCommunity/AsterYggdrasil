import {
	type FormEvent,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import { useBlocker, useLocation, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/common/ConfirmDialog";
import { EmptyState } from "@/components/common/EmptyState";
import { AdminDetailPageShell } from "@/components/layout/AdminDetailPageShell";
import { AdminReveal } from "@/components/layout/AdminReveal";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { handleApiError } from "@/hooks/useApiError";
import { useClipboard } from "@/hooks/useClipboard";
import { usePageTitle } from "@/hooks/usePageTitle";
import { adminReturnPathGuards, useAdminReturnTo } from "@/router/returnTo";
import { adminPaths } from "@/router/routePaths";
import { adminExternalAuthService } from "@/services/adminService";
import { isRequestCanceled } from "@/services/http";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthKind,
	ExternalAuthProviderKindInfo,
} from "@/types/api";
import { ExternalAuthCreateProgress } from "./ExternalAuthCreateProgress";
import {
	AccessPanel,
	ProviderFormFields,
	ProviderKindPanel,
	ProviderSummaryPanel,
} from "./ExternalAuthProviderFormPanels";
import {
	connectionRequirementsMissing,
	createPayload,
	defaultScopesForKind,
	type ExternalAuthCreateStep,
	type ExternalAuthProviderFormData,
	emptyExternalAuthForm,
	formatTestResult,
	formFromProvider,
	requiredFieldsMissing,
	sortExternalAuthProviderKinds,
	testParamsPayload,
	updatePayload,
} from "./shared";

type StepDirection = "idle" | "forward" | "backward";

function formForKind(kind: ExternalAuthProviderKindInfo | undefined) {
	return {
		...emptyExternalAuthForm,
		providerKind: kind?.kind ?? "oidc",
		scopes: defaultScopesForKind(kind),
	};
}

function formWithProviderKind(
	form: ExternalAuthProviderFormData,
	kind: ExternalAuthKind,
	descriptor: ExternalAuthProviderKindInfo | undefined,
): ExternalAuthProviderFormData {
	return {
		...form,
		authorizationUrl: "",
		issuerUrl: "",
		microsoftTenant: "common",
		microsoftTenantMode: "common",
		providerKind: kind,
		scopes: defaultScopesForKind(descriptor),
		tokenUrl: "",
		userinfoUrl: "",
	};
}

export function ExternalAuthProviderEditor({
	mode,
	providerId,
}: {
	mode: "create" | "edit";
	providerId?: number;
}) {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const location = useLocation();
	const { backPath } = useAdminReturnTo({
		allowPath: adminReturnPathGuards.externalAuthEditor,
		fallback: adminPaths.externalAuth,
	});
	const { copy } = useClipboard();
	const [providerKinds, setProviderKinds] = useState<
		ExternalAuthProviderKindInfo[]
	>([]);
	const [provider, setProvider] =
		useState<AdminExternalAuthProviderInfo | null>(null);
	const [form, setForm] = useState<ExternalAuthProviderFormData>(
		emptyExternalAuthForm,
	);
	const [initialFormJson, setInitialFormJson] = useState<string | null>(null);
	const [loading, setLoading] = useState(true);
	const [notFound, setNotFound] = useState(false);
	const [submitting, setSubmitting] = useState(false);
	const [testing, setTesting] = useState(false);
	const [testResult, setTestResult] = useState<string | null>(null);
	const [createStep, setCreateStep] = useState(0);
	const [createStepDirection, setCreateStepDirection] =
		useState<StepDirection>("idle");
	const [createStepTouched, setCreateStepTouched] = useState(false);
	const [formTouched, setFormTouched] = useState(false);
	const allowNavigateRef = useRef(false);

	usePageTitle(
		mode === "create"
			? t("admin.externalAuth.dialog.createTitle")
			: (provider?.display_name ?? t("admin.externalAuth.dialog.editTitle")),
	);

	useEffect(() => {
		let cancelled = false;
		const controller = new AbortController();
		setLoading(true);
		setNotFound(false);
		setTestResult(null);
		setCreateStep(0);
		setCreateStepTouched(false);
		setFormTouched(false);
		setCreateStepDirection("idle");
		async function load() {
			try {
				if (mode === "edit" && providerId != null) {
					const [kinds, item] = await Promise.all([
						adminExternalAuthService.kinds(controller.signal),
						adminExternalAuthService.get(providerId, controller.signal),
					]);
					if (cancelled) return;
					setProviderKinds(sortExternalAuthProviderKinds(kinds));
					setProvider(item);
					const nextForm = formFromProvider(item);
					setForm(nextForm);
					setInitialFormJson(JSON.stringify(nextForm));
				} else {
					const kinds = sortExternalAuthProviderKinds(
						await adminExternalAuthService.kinds(controller.signal),
					);
					if (cancelled) return;
					setProviderKinds(kinds);
					setProvider(null);
					const nextForm = formForKind(kinds[0]);
					setForm(nextForm);
					setInitialFormJson(JSON.stringify(nextForm));
				}
			} catch (error) {
				if (cancelled || isRequestCanceled(error)) return;
				handleApiError(error);
				setNotFound(true);
			} finally {
				if (!cancelled) setLoading(false);
			}
		}
		void load();
		return () => {
			cancelled = true;
			controller.abort();
		};
	}, [mode, providerId]);

	const selectedKind = useMemo(
		() =>
			providerKinds.find((kind) => kind.kind === form.providerKind) ??
			providerKinds[0] ??
			null,
		[form.providerKind, providerKinds],
	);

	const createSteps: ExternalAuthCreateStep[] = useMemo(
		() => [
			{
				title: t("admin.externalAuth.steps.type.title"),
				description: t("admin.externalAuth.steps.type.description"),
			},
			{
				title: t("admin.externalAuth.steps.connection.title"),
				description: t("admin.externalAuth.steps.connection.description"),
			},
			{
				title: t("admin.externalAuth.steps.review.title"),
				description: t("admin.externalAuth.steps.review.description"),
			},
		],
		[t],
	);
	const createLastStep = createSteps.length - 1;

	const connectionMissing = connectionRequirementsMissing(form, selectedKind);
	const requiredMissing = requiredFieldsMissing(form, selectedKind);
	const testDisabled = testing || submitting || connectionMissing;
	const submitDisabled =
		submitting ||
		requiredMissing ||
		(mode === "create" && providerKinds.length === 0);
	const dirty =
		mode === "create" &&
		!submitting &&
		initialFormJson != null &&
		(createStep > 0 || JSON.stringify(form) !== initialFormJson);

	const blocker = useBlocker(
		useCallback(() => {
			if (allowNavigateRef.current) return false;
			return (
				mode === "create" &&
				!submitting &&
				initialFormJson != null &&
				(createStep > 0 || JSON.stringify(form) !== initialFormJson)
			);
		}, [createStep, form, initialFormJson, mode, submitting]),
	);

	useEffect(() => {
		if (!dirty) return;
		const handleBeforeUnload = (event: BeforeUnloadEvent) => {
			event.preventDefault();
		};
		window.addEventListener("beforeunload", handleBeforeUnload);
		return () => window.removeEventListener("beforeunload", handleBeforeUnload);
	}, [dirty]);

	const resetCreateStepTouched = useCallback(() => {
		setCreateStepTouched(false);
	}, []);

	const changeCreateStep = useCallback(
		(nextStep: number) => {
			const clamped = Math.max(0, Math.min(createLastStep, nextStep));
			if (clamped !== createStep) {
				setCreateStepDirection(clamped > createStep ? "forward" : "backward");
			}
			setCreateStep(clamped);
			resetCreateStepTouched();
		},
		[createLastStep, createStep, resetCreateStepTouched],
	);

	function setField<K extends keyof ExternalAuthProviderFormData>(
		key: K,
		value: ExternalAuthProviderFormData[K],
	) {
		setForm((current) => ({ ...current, [key]: value }));
		setTestResult(null);
	}

	function setProviderKind(kind: ExternalAuthKind) {
		const descriptor = providerKinds.find((item) => item.kind === kind);
		setForm((current) => formWithProviderKind(current, kind, descriptor));
		setTestResult(null);
	}

	function goCreateNext() {
		setCreateStepTouched(true);
		if (createStep === 0 && providerKinds.length === 0) return;
		if (createStep === 1 && requiredMissing) return;
		changeCreateStep(createStep + 1);
	}

	function goCreateBack() {
		changeCreateStep(createStep - 1);
	}

	async function copyCallback(value: string) {
		if (await copy(value)) {
			toast.success(t("common.copied"));
		} else {
			toast.error(t("errors.unexpected_error"));
		}
	}

	async function testConnection() {
		if (connectionMissing) return;
		try {
			setTesting(true);
			const result = await adminExternalAuthService.testParams(
				testParamsPayload(form, selectedKind),
			);
			setTestResult(formatTestResult(t, result));
			toast.success(t("admin.externalAuth.testComplete"));
		} catch (error) {
			handleApiError(error);
		} finally {
			setTesting(false);
		}
	}

	async function submitProvider() {
		if (submitting) return;
		if (requiredMissing) {
			setCreateStepTouched(true);
			setFormTouched(true);
			return;
		}
		setSubmitting(true);
		try {
			if (mode === "create") {
				const created = await adminExternalAuthService.create(
					createPayload(form, selectedKind),
				);
				allowNavigateRef.current = true;
				toast.success(t("admin.externalAuth.created"));
				await navigate(`/app/admin/external-auth/${created.id}`, {
					replace: true,
					state: location.state,
				});
				return;
			}
			if (!provider) return;
			const updated = await adminExternalAuthService.update(
				provider.id,
				updatePayload(form, selectedKind),
			);
			setProvider(updated);
			const nextForm = formFromProvider(updated);
			setForm(nextForm);
			setInitialFormJson(JSON.stringify(nextForm));
			toast.success(t("admin.externalAuth.updated"));
		} catch (error) {
			handleApiError(error);
		} finally {
			setSubmitting(false);
		}
	}

	function handleFormSubmit(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (mode === "create" && createStep < createLastStep) {
			goCreateNext();
			return;
		}
		void submitProvider();
	}

	const stepPanelClass =
		createStepDirection === "idle"
			? undefined
			: `animate-in fade-in duration-[360ms] motion-reduce:animate-none ${
					createStepDirection === "forward"
						? "slide-in-from-right-6"
						: "slide-in-from-left-6"
				}`;

	const backToProviders = () => void navigate(backPath);

	if (loading) {
		return (
			<AppPageShell>
				<AdminDetailPageShell
					backLabel={t("admin.externalAuth.backToProviders")}
					title={
						mode === "create"
							? t("admin.externalAuth.dialog.createTitle")
							: t("admin.externalAuth.dialog.editTitle")
					}
					description={t("admin.externalAuth.dialog.description")}
					onBack={backToProviders}
				>
					<div className="rounded-xl bg-card p-8 text-sm text-muted-foreground">
						{t("common.loading")}
					</div>
				</AdminDetailPageShell>
			</AppPageShell>
		);
	}

	if (mode === "edit" && (notFound || !provider)) {
		return (
			<AppPageShell>
				<AdminDetailPageShell
					backLabel={t("admin.externalAuth.backToProviders")}
					title={t("admin.externalAuth.notFoundTitle")}
					onBack={backToProviders}
				>
					<div className="rounded-xl bg-card">
						<EmptyState
							icon={<Icon name="Globe" className="size-5" />}
							title={t("admin.externalAuth.notFoundTitle")}
							description={t("admin.externalAuth.notFoundDescription")}
							action={
								<Button
									type="button"
									variant="outline"
									onClick={backToProviders}
								>
									<Icon name="ArrowLeft" className="mr-2 size-4" />
									{t("admin.externalAuth.backToProviders")}
								</Button>
							}
						/>
					</div>
				</AdminDetailPageShell>
			</AppPageShell>
		);
	}

	const isCreate = mode === "create";
	const summaryPanel = (
		<ProviderSummaryPanel
			form={form}
			provider={provider}
			providerKinds={providerKinds}
			selectedKind={selectedKind}
		/>
	);
	const formFields = (
		<ProviderFormFields
			createStepTouched={isCreate ? createStepTouched : formTouched}
			form={form}
			onCopyCallbackUrl={(value) => void copyCallback(value)}
			onFieldChange={setField}
			onTestConnection={() => void testConnection()}
			provider={provider}
			selectedKind={selectedKind}
			testDisabled={testDisabled}
			testResult={testResult}
			testing={testing}
		/>
	);

	const pageActions = isCreate ? (
		<>
			{createStep > 0 ? (
				<Button
					type="button"
					variant="outline"
					size="sm"
					disabled={submitting}
					onClick={goCreateBack}
				>
					{t("common.back")}
				</Button>
			) : null}
			{createStep === 1 ? (
				<Button
					type="button"
					variant="outline"
					size="sm"
					disabled={testDisabled}
					onClick={() => void testConnection()}
				>
					<Icon
						name={testing ? "Spinner" : "WifiHigh"}
						className={`mr-2 size-4 ${testing ? "animate-spin" : ""}`}
					/>
					{t("admin.externalAuth.test")}
				</Button>
			) : null}
			{createStep < createLastStep ? (
				<Button
					type="button"
					size="sm"
					disabled={
						submitting || (createStep === 0 && providerKinds.length === 0)
					}
					onClick={goCreateNext}
				>
					{t("common.next")}
				</Button>
			) : (
				<Button
					type="button"
					size="sm"
					disabled={submitDisabled}
					onClick={() => void submitProvider()}
				>
					<Icon
						name={submitting ? "Spinner" : "Plus"}
						className={`mr-2 size-4 ${submitting ? "animate-spin" : ""}`}
					/>
					{t("common.create")}
				</Button>
			)}
		</>
	) : (
		<>
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={testDisabled}
				onClick={() => void testConnection()}
			>
				<Icon
					name={testing ? "Spinner" : "WifiHigh"}
					className={`mr-2 size-4 ${testing ? "animate-spin" : ""}`}
				/>
				{t("admin.externalAuth.test")}
			</Button>
			<Button
				type="button"
				size="sm"
				disabled={submitDisabled}
				onClick={() => void submitProvider()}
			>
				<Icon
					name={submitting ? "Spinner" : "FloppyDisk"}
					className={`mr-2 size-4 ${submitting ? "animate-spin" : ""}`}
				/>
				{t("common.save")}
			</Button>
		</>
	);

	return (
		<AppPageShell>
			<AdminDetailPageShell
				backLabel={t("admin.externalAuth.backToProviders")}
				title={
					isCreate
						? t("admin.externalAuth.dialog.createTitle")
						: (provider?.display_name ??
							t("admin.externalAuth.dialog.editTitle"))
				}
				description={t("admin.externalAuth.dialog.description")}
				onBack={backToProviders}
				actions={pageActions}
			>
				<form
					id="external-auth-provider-form"
					autoComplete="off"
					className="flex min-h-0 flex-1 flex-col"
					onSubmit={handleFormSubmit}
				>
					{isCreate ? (
						<AdminReveal className="space-y-5">
							<ExternalAuthCreateProgress
								createStep={createStep}
								createSteps={createSteps}
								onCreateStepChange={changeCreateStep}
							/>
							<div className="rounded-xl bg-secondary/40 p-4 sm:p-5">
								<div key={createStep} className={stepPanelClass}>
									{createStep === 0 ? (
										<ProviderKindPanel
											form={form}
											onCreateStepChange={changeCreateStep}
											onProviderKindChange={setProviderKind}
											providerKinds={providerKinds}
										/>
									) : createStep === 1 ? (
										<div className="grid gap-5 lg:grid-cols-[minmax(0,1fr)_18rem]">
											<div className="min-w-0">{formFields}</div>
											<div className="min-w-0">{summaryPanel}</div>
										</div>
									) : (
										<div className="grid gap-5 lg:grid-cols-[minmax(0,1fr)_18rem]">
											<div className="min-w-0">
												<AccessPanel form={form} onFieldChange={setField} />
											</div>
											<div className="min-w-0">{summaryPanel}</div>
										</div>
									)}
								</div>
							</div>
						</AdminReveal>
					) : (
						<div className="grid gap-8 lg:grid-cols-[minmax(0,1fr)_18rem]">
							<AdminReveal className="min-w-0 space-y-5" delay={75}>
								{formFields}
								<AccessPanel form={form} onFieldChange={setField} />
							</AdminReveal>
							<AdminReveal className="min-w-0 lg:sticky lg:top-6 lg:self-start">
								{summaryPanel}
							</AdminReveal>
						</div>
					)}
				</form>
			</AdminDetailPageShell>

			{isCreate ? (
				<ConfirmDialog
					open={blocker.state === "blocked"}
					onOpenChange={(open) => {
						if (!open && blocker.state === "blocked") blocker.reset();
					}}
					title={t("admin.externalAuth.discardTitle")}
					description={t("admin.externalAuth.discardDescription")}
					cancelLabel={t("common.cancel")}
					confirmLabel={t("admin.externalAuth.discardConfirm")}
					variant="destructive"
					onConfirm={() => {
						if (blocker.state === "blocked") blocker.proceed();
					}}
				/>
			) : null}
		</AppPageShell>
	);
}
