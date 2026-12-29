import { withQuery } from "@/lib/query";
import type {
	AccountAuditLogPage,
	AccountAuditLogQuery,
	AccountOverview,
	AccountUserBanListQuery,
	AccountUserBanPage,
} from "@/types/api";
import { api } from "./http";

function read<T>(url: string, signal?: AbortSignal) {
	return signal ? api.get<T>(url, { signal }) : api.get<T>(url);
}

export const accountService = {
	overview: (signal?: AbortSignal) =>
		read<AccountOverview>("/me/overview", signal),
	listAuditLogs: (params: AccountAuditLogQuery = {}, signal?: AbortSignal) =>
		read<AccountAuditLogPage>(
			withQuery("/me/audit-logs", {
				limit: params.limit,
				action: params.action,
				entity_type: params.entity_type,
				entity_id: params.entity_id,
				after: params.after,
				before: params.before,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	listBans: (params: AccountUserBanListQuery = {}, signal?: AbortSignal) =>
		read<AccountUserBanPage>(
			withQuery("/me/bans", {
				limit: params.limit,
				scope: params.scope,
				status: params.status,
				effective_only: params.effective_only,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
};
