import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { AdminTableList } from "@/components/common/AdminTableList";
import { ConfirmDialog } from "@/components/common/ConfirmDialog";
import { ListPagination } from "@/components/common/ListPagination";
import { RefreshButton } from "@/components/common/RefreshButton";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { TooltipProvider } from "@/components/ui/tooltip";
import { adminReturnToState } from "@/router/returnTo";
import { adminExternalAuthProviderPath, adminPaths } from "@/router/routePaths";
import {
	ExternalAuthProvidersTableHeader,
	ExternalAuthProvidersTableRow,
} from "./ExternalAuthProvidersTable";
import { EXTERNAL_AUTH_PAGE_SIZE_OPTIONS } from "./shared";
import { useAdminExternalAuthPageController } from "./useAdminExternalAuthPageController";

export default function AdminExternalAuthPage() {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const location = useLocation();
	const {
		actions,
		currentPage,
		deletingProvider,
		list,
		pageSize,
		providerKinds,
		testingId,
		totalPages,
		updatePagination,
	} = useAdminExternalAuthPageController();

	const headerRow = useMemo(() => <ExternalAuthProvidersTableHeader />, []);
	const pagination = useMemo(
		() => (
			<ListPagination
				total={list.total}
				currentPage={currentPage}
				totalPages={totalPages}
				pageSize={pageSize}
				pageSizeOptions={EXTERNAL_AUTH_PAGE_SIZE_OPTIONS}
				prevDisabled={list.prevPageDisabled}
				nextDisabled={list.nextPageDisabled}
				onPrevious={list.goPrevious}
				onNext={list.goNext}
				onPageSizeChange={(next) => {
					updatePagination({ pageSize: next });
				}}
			/>
		),
		[
			currentPage,
			list.goNext,
			list.goPrevious,
			list.nextPageDisabled,
			list.prevPageDisabled,
			list.total,
			pageSize,
			totalPages,
			updatePagination,
		],
	);
	const createAction = (
		<Button
			type="button"
			size="sm"
			onClick={() =>
				void navigate(adminPaths.externalAuthNew, {
					state: adminReturnToState(location),
				})
			}
		>
			<Icon name="Plus" className="mr-2 size-4" />
			{t("admin.externalAuth.create")}
		</Button>
	);

	return (
		<AppPageShell>
			<AdminPageHeader
				title={t("admin.externalAuth.title")}
				description={t("admin.externalAuth.description")}
				actions={
					<>
						{createAction}
						<RefreshButton
							loading={list.loading}
							onClick={() => void list.reload()}
						/>
					</>
				}
			/>

			<TooltipProvider delay={100}>
				<AdminTableList
					loading={list.loading}
					items={list.items}
					columns={4}
					rows={6}
					emptyIcon={<Icon name="Globe" className="size-5" />}
					emptyTitle={t("admin.externalAuth.emptyTitle")}
					emptyDescription={t("admin.externalAuth.emptyDescription")}
					emptyAction={createAction}
					headerRow={headerRow}
					pagination={pagination}
					renderRow={(provider) => (
						<ExternalAuthProvidersTableRow
							key={provider.id}
							provider={provider}
							providerKinds={providerKinds}
							deletingId={deletingProvider?.id ?? null}
							testingId={testingId}
							onEdit={() =>
								void navigate(adminExternalAuthProviderPath(provider.id), {
									state: adminReturnToState(location),
								})
							}
							onCopyCallbackUrl={(value) => void actions.copyCallback(value)}
							onTestProvider={(item) => void actions.testProvider(item)}
							onRequestDelete={actions.setDeletingProvider}
						/>
					)}
				/>
			</TooltipProvider>

			<ConfirmDialog
				open={Boolean(deletingProvider)}
				onOpenChange={(open) => {
					if (!open) actions.setDeletingProvider(null);
				}}
				title={t("admin.externalAuth.deleteTitle", {
					name: deletingProvider?.display_name ?? "",
				})}
				description={t("admin.externalAuth.deleteDescription")}
				cancelLabel={t("common.cancel")}
				confirmLabel={t("common.delete")}
				variant="destructive"
				onConfirm={() => void actions.deleteProvider()}
			/>
		</AppPageShell>
	);
}
