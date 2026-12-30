import { useResourceQuery } from "@/hooks/useResourceQuery";
import { accountService } from "@/services/accountService";
import type { AccountUserBanInfo } from "@/types/api";

const ACTIVE_BANS_LIMIT = 8;

/**
 * Loads the signed-in account's currently effective capability bans for the
 * overview hero and the account settings status card.
 */
export function useActiveCapabilityBans(enabled = true) {
	const { data, loading, error } = useResourceQuery<AccountUserBanInfo[]>({
		clearOnError: true,
		deps: [],
		enabled,
		load: async ({ signal }) =>
			(
				await accountService.listBans(
					{ effective_only: true, limit: ACTIVE_BANS_LIMIT },
					signal,
				)
			).items.filter((ban) => ban.effective),
	});

	return {
		bans: data ?? [],
		loading: enabled && loading,
		unavailable: enabled && !loading && error != null,
	};
}
