import { useCallback } from "react";
import { AuditLogPage } from "@/components/audit/AuditLogPage";
import { adminAuditService } from "@/services/adminService";

export default function AdminAuditPage() {
	const listAuditLogs = useCallback(
		(
			query: Parameters<typeof adminAuditService.list>[0],
			signal: AbortSignal,
		) => adminAuditService.list(query, signal),
		[],
	);

	return (
		<AuditLogPage
			exportCsv={adminAuditService.export}
			list={listAuditLogs}
			showActor
			translationPrefix="admin.auditPage"
		/>
	);
}
